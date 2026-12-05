/**
 * The people of a workspace asked for by their identifiers (`POST /w/{workspaceId}/users`).
 * The server takes at most [`USERS_AT_ONCE`] identifiers in a request, so a long list
 * is asked for in parts. A few requests are under way at once ([`LOOKUPS_AT_ONCE`]),
 * for every asking together, and the rest wait their turn: a board that names
 * thousands of people the snapshot did not tell of asks for them in turns, not in one
 * burst. A request that has no answer after [`LOOKUP_TIMEOUT_MS`] is given up and its
 * turn handed on, so that one stalled lookup does not hold back every later one; it fails
 * as a request without an answer does, and its people are asked for again next time.
 *
 * A board's snapshot that told of everyone it names says, too, whom of them its reader
 * does not see (`leaveUnasked`): the asking that follows it in the same task, the
 * reading of the board learning whom it names, leaves them out, as the server would.
 * The task over, they are asked for as anyone else: what the snapshot said is not kept.
 */
import { BackendError, type User } from '../state/backend.ts';

import { userOf, type Schemas } from './convert.ts';

/** How many identifiers the server takes in one request. */
export const USERS_AT_ONCE = 200;

/** How many requests for people are under way at once, at most. */
export const LOOKUPS_AT_ONCE = 3;

/** How long a request for people may go without an answer before it is given up. */
export const LOOKUP_TIMEOUT_MS = 30_000;

/**
 * Asks the server for the people of `workspaceId` among `ids` (at most [`USERS_AT_ONCE`]),
 * until `signal` gives the request up.
 */
export type SendLookup = (
  workspaceId: string,
  ids: string[],
  signal: AbortSignal,
) => Promise<Schemas['User'][]>;

export class UserLookups {
  readonly #send: SendLookup;
  /** Requests under way. */
  #running = 0;
  /** Requests waiting for one under way to end, the oldest first. */
  readonly #waiting: (() => void)[] = [];
  /** Whom a snapshot just said its reader does not see, by workspace, for this task alone. */
  readonly #unseen = new Map<string, ReadonlySet<string>>();

  constructor(send: SendLookup) {
    this.#send = send;
  }

  /**
   * Leaves `ids` out of what is asked for in `workspaceId` for the rest of this task:
   * a board's snapshot that told of everyone it names just said its reader does not
   * see them.
   */
  leaveUnasked(workspaceId: string, ids: ReadonlySet<string>): void {
    if (ids.size === 0) return;
    // With what another snapshot of the workspace said in this task.
    const before = this.#unseen.get(workspaceId);
    const unseen = before ? new Set([...before, ...ids]) : ids;
    this.#unseen.set(workspaceId, unseen);
    setTimeout(() => {
      if (this.#unseen.get(workspaceId) === unseen) this.#unseen.delete(workspaceId);
    }, 0);
  }

  /**
   * The people of `workspaceId` among `userIds`, each asked for once. The server leaves
   * out whom the reader does not see.
   */
  async usersById(workspaceId: string, userIds: readonly string[]): Promise<User[]> {
    const unseen = this.#unseen.get(workspaceId);
    const ids = [...new Set(userIds)].filter((id) => unseen?.has(id) !== true);
    const parts: string[][] = [];
    for (let at = 0; at < ids.length; at += USERS_AT_ONCE) {
      parts.push(ids.slice(at, at + USERS_AT_ONCE));
    }
    const found = await Promise.all(
      parts.map((part) => this.#inTurn((signal) => this.#send(workspaceId, part, signal))),
    );
    return found.flat().map(userOf);
  }

  /**
   * Runs `work` once fewer than [`LOOKUPS_AT_ONCE`] requests are under way, for
   * [`LOOKUP_TIMEOUT_MS`] at most: then its signal gives it up and it fails, whether
   * or not the request heeds the signal.
   */
  async #inTurn<T>(work: (signal: AbortSignal) => Promise<T>): Promise<T> {
    if (this.#running < LOOKUPS_AT_ONCE) this.#running += 1;
    else await new Promise<void>((go) => this.#waiting.push(go));
    const giveUp = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<never>((_, fail) => {
      timer = setTimeout(() => {
        giveUp.abort();
        fail(new BackendError(0, { detail: 'POST /users: no answer' }));
      }, LOOKUP_TIMEOUT_MS);
    });
    try {
      return await Promise.race([work(giveUp.signal), late]);
    } finally {
      clearTimeout(timer);
      // The turn goes to the oldest waiting, if any; else it is free.
      const next = this.#waiting.shift();
      if (next) next();
      else this.#running -= 1;
    }
  }
}
