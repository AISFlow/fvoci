/**
 * Keeping an optimistic copy steady while writes are under way.
 *
 * A store shows a change at once and then sends it. If two changes of the
 * same thing are sent one after the other, the answer to the first describes
 * the thing without the second change; showing it would take the second
 * change off the screen for a moment. So while writes of a thing are under
 * way, versions arriving from the backend (answers and change messages
 * alike) are held, and the newest of them is applied when the last write has
 * come back.
 */

import { sameValue } from './inverse-values.ts';

interface Versioned {
  id: string;
  updatedAt: number;
}

function newer<T extends Versioned>(first: T | undefined, second: T | undefined): T | undefined {
  if (!first) return second;
  if (!second) return first;
  return second.updatedAt >= first.updatedAt ? second : first;
}

export class PendingWrites<T extends Versioned> {
  readonly #under = new Map<string, number>();
  readonly #held = new Map<string, T>();
  readonly #waiters = new Map<string, (() => void)[]>();

  /** A write of `id` is being sent. */
  begin(id: string): void {
    this.#under.set(id, (this.#under.get(id) ?? 0) + 1);
  }

  /** Resolves once no write of `id` is under way. */
  settled(id: string): Promise<void> {
    if (!this.#under.has(id)) return Promise.resolve();
    return new Promise((resolve) => {
      const list = this.#waiters.get(id) ?? [];
      list.push(resolve);
      this.#waiters.set(id, list);
    });
  }

  /**
   * A write of `id` came back, with `answer` if it succeeded. Returns the
   * version to show now, if this was the last write under way and the
   * backend said anything about the thing meanwhile.
   */
  end(id: string, answer?: T): T | undefined {
    const left = (this.#under.get(id) ?? 1) - 1;
    const latest = newer(this.#held.get(id), answer);
    if (left > 0) {
      this.#under.set(id, left);
      if (latest) this.#held.set(id, latest);
      return undefined;
    }
    this.#under.delete(id);
    this.#held.delete(id);
    const waiters = this.#waiters.get(id);
    if (waiters) {
      this.#waiters.delete(id);
      for (const wake of waiters) wake();
    }
    return latest;
  }

  /** A version arrived from the backend. True: show it now. False: it is held. */
  receive(version: T): boolean {
    if (!this.#under.has(version.id)) return true;
    this.#held.set(version.id, newer(this.#held.get(version.id), version) ?? version);
    return false;
  }
}

/** `items` with `item` put in place of the one with its identifier, or added. */
export function put<T extends { id: string }>(items: readonly T[], item: T): T[] {
  const at = items.findIndex((existing) => existing.id === item.id);
  if (at === -1) return [...items, item];
  const next = [...items];
  next[at] = item;
  return next;
}

/** `items` with a version from the backend taken in, unless what is there is newer. */
export function take<T extends Versioned>(items: readonly T[], version: T): T[] {
  const existing = items.find((item) => item.id === version.id);
  if (existing && existing.updatedAt > version.updatedAt) return items as T[];
  return put(items, version);
}

/**
 * A list read again over the one shown, after changes may have been missed:
 * what was read, except where what is shown is newer, or a write under way
 * holds it (`hold` false: keep what is shown); and what arrived while the
 * list was being read. What was shown when the reading began (`before`) and
 * is not in what was read is gone; so is what was shown then and was taken
 * off meanwhile (a deletion arrived while reading), even if the reading,
 * older, still has it.
 */
export function reread<T extends Versioned>(
  shown: readonly T[],
  read: readonly T[],
  before: readonly string[],
  hold: (item: T) => boolean = () => true,
): T[] {
  const wasRead = new Set(read.map((item) => item.id));
  const wasShown = new Set(before);
  const shownById = new Map<string, T>();
  for (const item of shown) if (!shownById.has(item.id)) shownById.set(item.id, item);
  const next: T[] = [];
  for (const item of read) {
    const current = shownById.get(item.id);
    if (!current && wasShown.has(item.id)) continue;
    if (!hold(item)) next.push(current ?? item);
    else next.push(current && current.updatedAt > item.updatedAt ? current : item);
  }
  for (const item of shown) {
    if (!wasRead.has(item.id) && !wasShown.has(item.id)) next.push(item);
  }
  return next;
}

/**
 * A view write that succeeded, from the version of the view it was written
 * over: the version it made (`to`), and the fields someone else changed
 * between the two (`drifted`).
 */
interface ViewStep {
  to: number;
  drifted: ReadonlySet<string>;
}

/** The fields a view patch writes. */
function fieldsOf(patch: {
  updatedFields?: Record<string, unknown>;
  deletedFields?: string[];
}): string[] {
  return [...Object.keys(patch.updatedFields ?? {}), ...(patch.deletedFields ?? [])];
}

/**
 * The fields of `after` that are not what `before` with `sent` makes: those
 * another write changed between the two. Compared whatever the order of keys.
 */
function driftedFields(
  sent: { updatedFields?: Record<string, unknown>; deletedFields?: string[] },
  before: Record<string, unknown>,
  after: Record<string, unknown>,
): Set<string> {
  const expected: Record<string, unknown> = { ...before, ...sent.updatedFields };
  for (const key of sent.deletedFields ?? []) Reflect.deleteProperty(expected, key);
  const keys = new Set([...Object.keys(expected), ...Object.keys(after)]);
  return new Set([...keys].filter((key) => !sameValue(expected[key], after[key])));
}

/**
 * Runs writes of one block in turn so two quick ones do not pass each other,
 * and advances `readAt` along queued view writes from each succeeded write's
 * returned `updatedAt` so a write does not get 409 from the client's own
 * earlier write in the queue: only where no other write changed meanwhile
 * the fields the queued write sends.
 */
export class BlockTurns {
  readonly #writes = new Map<string, Promise<void>>();
  readonly #advanced = new Map<string, Map<number, ViewStep>>();
  readonly #conditional = new Map<string, number>();

  /** True when at least one queued write on `blockId` carries `readAt`. */
  hasConditionalWaiter(blockId: string): boolean {
    return (this.#conditional.get(blockId) ?? 0) > 0;
  }

  /** Runs `write` once earlier writes of `blockId` have ended, however they ended. */
  run<T>(blockId: string, write: () => Promise<T>): Promise<T> {
    const before = this.#writes.get(blockId) ?? Promise.resolve();
    const running = before.then(write);
    const settled = running.then(
      () => undefined,
      () => undefined,
    );
    this.#writes.set(blockId, settled);
    void settled.then(() => {
      if (this.#writes.get(blockId) === settled) {
        this.#writes.delete(blockId);
        this.#advanced.delete(blockId);
      }
    });
    return running;
  }

  /**
   * Runs a view patch in turn for `viewId`, forwarding `patch.readAt` along
   * this queue's succeeded writes when it matches an earlier write's base
   * `updatedAt`. A failed write does not advance the chain. Nor does a step
   * past which a field this patch sends was changed by another write: a write
   * sent with `readAt` was written over that very version, so nobody else
   * changed anything; for one sent without, its base (`before`) is only what
   * this client believed, and what the answer holds besides the write itself
   * is another editor's (their move of a canvas card, a new card order). The
   * patch then keeps its `readAt` and is refused (409), to be read again.
   */
  patchView<
    T extends { updatedAt: number; fields: object },
    P extends {
      readAt?: number;
      updatedFields?: Record<string, unknown>;
      deletedFields?: string[];
    },
  >(
    viewId: string,
    patch: P,
    send: (sent: P, conditionalQueued: boolean) => Promise<{ before: T; after: T }>,
  ): Promise<T> {
    if (patch.readAt !== undefined) {
      this.#conditional.set(viewId, (this.#conditional.get(viewId) ?? 0) + 1);
    }
    return this.run(viewId, async () => {
      if (patch.readAt !== undefined) {
        const left = (this.#conditional.get(viewId) ?? 1) - 1;
        if (left > 0) this.#conditional.set(viewId, left);
        else this.#conditional.delete(viewId);
      }
      const readAt =
        patch.readAt === undefined
          ? undefined
          : this.#resolve(viewId, patch.readAt, fieldsOf(patch));
      const sent = readAt === patch.readAt ? patch : { ...patch, readAt };
      const { before, after } = await send(sent, this.hasConditionalWaiter(viewId));
      const from = sent.readAt ?? before.updatedAt;
      if (after.updatedAt > from) {
        const drifted =
          sent.readAt === undefined
            ? driftedFields(
                sent,
                before.fields as Record<string, unknown>,
                after.fields as Record<string, unknown>,
              )
            : new Set<string>();
        let map = this.#advanced.get(viewId);
        if (!map) {
          map = new Map();
          this.#advanced.set(viewId, map);
        }
        map.set(from, { to: after.updatedAt, drifted });
      }
      return after;
    });
  }

  /** `readAt` moved along the steps of the queue over which none of `fields` drifted. */
  #resolve(viewId: string, readAt: number, fields: readonly string[]): number {
    const map = this.#advanced.get(viewId);
    let current = readAt;
    for (;;) {
      const step = map?.get(current);
      if (!step || fields.some((field) => step.drifted.has(field))) return current;
      current = step.to;
    }
  }
}
