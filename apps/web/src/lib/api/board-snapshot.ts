/**
 * A board as its reader opens it (`getBoardSnapshot`): the board, its views,
 * its cards, its members, what the reader may do there and the people these
 * name, read by the server in one snapshot and answered at once, where they
 * were five reads and a lookup of names.
 *
 * The answer of each board read of late is kept with its `ETag`, a few boards
 * at most ([`KeptSnapshots`]): reading the board again asks with it
 * (`If-None-Match`), and a `304` is the answer kept. The server makes the tag
 * of everything the reader is told and of who they are, so a tag kept for one
 * reader matches nothing another one is answered. The answer is asked past
 * the browser's own cache (`no-store`), which keeps none of it.
 */
import type { BoardView, Container, ContainerMember } from '../logic/wire.ts';
import { BackendError, type BoardSnapshot, type CardSummary } from '../state/backend.ts';
import { pagesTogether } from '../state/page-reads.ts';
import { assignedIds, authorIds, memberId } from '../state/user-names.ts';

import type { InWorkspaceFn } from './block-requests.ts';
import { cardOf, containerOf, memberOf, userOf, viewOf, type Schemas } from './convert.ts';
import type { RequestOptions } from './http.ts';
import type { WorkspacePath } from './requests.ts';

/** How many boards' answers are kept at most: the last ones read. */
export const KEPT_SNAPSHOTS = 8;

/**
 * The answer of a board's snapshot, as its body came, and its tag: each read
 * of it is an answer of its own, which no reader can change for the next one.
 */
interface Kept {
  readonly etag: string;
  readonly body: string;
}

/** The answers of the boards read last, by board, the one read longest ago first. */
export class KeptSnapshots {
  readonly #kept = new Map<string, Kept>();

  /** The answer kept of `boardId`, which is then the one read last. */
  take(boardId: string): Kept | undefined {
    const kept = this.#kept.get(boardId);
    if (kept) this.keep(boardId, kept);
    return kept;
  }

  /** Keeps `kept` as the answer of `boardId`, forgetting the oldest past [`KEPT_SNAPSHOTS`]. */
  keep(boardId: string, kept: Kept): void {
    this.#kept.delete(boardId);
    this.#kept.set(boardId, kept);
    for (const oldest of this.#kept.keys()) {
      if (this.#kept.size <= KEPT_SNAPSHOTS) break;
      this.#kept.delete(oldest);
    }
  }

  forget(boardId: string): void {
    this.#kept.delete(boardId);
  }
}

/** What reading a board this way keeps for later requests, as its five reads keep it. */
export interface SnapshotDeps {
  readonly inWorkspace: InWorkspaceFn;
  /** Sends a request under the workspace and gives back its answer as it comes. */
  readonly respond: (
    path: WorkspacePath,
    params: Record<string, string>,
    options: RequestOptions,
  ) => Promise<Response>;
  /** The answers read before, which a `304` stands for. */
  readonly kept: KeptSnapshots;
  /** The workspace of the board, for the paths of its later requests. */
  learnPlaces(boards: readonly Container[]): void;
  /** Each view as read, which later writes of it start from. */
  learnView(view: BoardView): void;
  /** Whom the snapshot said its reader does not see: not asked for in the rest of this task. */
  leaveUnasked(workspaceId: string, ids: ReadonlySet<string>): void;
}

/** The server's answer for `boardId`: the one kept, where the server says it is still the answer. */
async function told(deps: SnapshotDeps, boardId: string): Promise<Schemas['BoardSnapshot']> {
  const path = '/boards/{boardId}/snapshot';
  const kept = deps.kept.take(boardId);
  const headers: Record<string, string> = kept ? { 'If-None-Match': kept.etag } : {};
  const response = await deps.respond(path, { boardId }, { headers, cache: 'no-store' });
  if (response.status === 304 && kept) return JSON.parse(kept.body) as Schemas['BoardSnapshot'];
  let body: string;
  let answer: Schemas['BoardSnapshot'];
  try {
    body = await response.text();
    answer = JSON.parse(body) as Schemas['BoardSnapshot'];
  } catch {
    deps.kept.forget(boardId);
    throw new BackendError(0, { detail: `GET ${path}: not the server's answer` });
  }
  const etag = response.headers.get('ETag');
  if (etag) deps.kept.keep(boardId, { etag, body });
  else deps.kept.forget(boardId);
  return answer;
}

/**
 * Whom the snapshot said its reader does not see: when it told of everyone its
 * own parts name (`usersComplete`: the board's maker, the writers and assignees
 * of its page of cards, its members), those of them it did not tell of. Past
 * its bound it says nothing of whom it left out.
 */
function unseenBy(
  answer: Schemas['BoardSnapshot'],
  board: Container,
  firstCards: readonly CardSummary[],
  members: readonly ContainerMember[],
): ReadonlySet<string> {
  if (!answer.usersComplete) return new Set();
  const told = new Set(answer.users.map((user) => user.id));
  const named = [
    board.createdBy,
    ...authorIds(firstCards),
    ...assignedIds(firstCards, board.cardProperties),
    ...members.map(memberId),
  ];
  return new Set(named.filter((id) => !told.has(id)));
}

/**
 * The board `boardId` as its reader opens it. The snapshot holds the first
 * page of the cards: a full one is followed by the next pages, read as `cards`
 * reads them, so that what is answered is every card. Those pages are read
 * again whether the snapshot changed or not: its tag is of the first alone.
 */
export async function readBoardSnapshot(
  deps: SnapshotDeps,
  boardId: string,
): Promise<BoardSnapshot> {
  const answer = await told(deps, boardId);
  const board = containerOf(answer.board);
  deps.learnPlaces([board]);
  const views = answer.views.map(viewOf);
  for (const view of views) deps.learnView(view);
  const read = await pagesTogether((paging) =>
    paging.page === 0
      ? Promise.resolve(answer.cards)
      : deps.inWorkspace<Schemas['Card'][]>(
          '/boards/{boardId}/cards',
          { boardId },
          { query: { ...paging } },
        ),
  );
  const cards = read.map(cardOf);
  // The first page comes first, each card of it once.
  const firstCards = cards.slice(0, answer.cards.length);
  const members = answer.members.map(memberOf);
  // The reading of the board, which follows in this task, does not ask for them.
  deps.leaveUnasked(board.workspaceId, unseenBy(answer, board, firstCards, members));
  return {
    board,
    views,
    cards,
    members,
    permissions: answer.permissions,
    users: answer.users.map(userOf),
  };
}
