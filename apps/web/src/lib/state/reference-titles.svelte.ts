/**
 * What the references of the bodies on screen name (`References.resolve`,
 * batched per turn), kept current by board/wiki change events and refreshed
 * on reconnect or workspace re-entry. One per `Workspace` (`referenceTitles`),
 * scoped by the entered workspace (`${workspaceId}/${id}`); a change heard
 * while a request is in flight always wins over the stale response.
 */
import { SvelteMap } from 'svelte/reactivity';

import { cardsNamed } from '../logic/card-numbers.ts';

import { isBackendError, type Change, type WorkspaceInfo } from './backend.ts';
import type { BoardStore } from './board.svelte.ts';
import {
  linkedBlocksOfChange,
  linkedOfCard,
  recentLinkedCards,
  REFERENCES_AT_ONCE,
  type LinkedBlock,
} from './references.ts';
import type { Paging } from './trash-reads.ts';
import { isOpen } from './workspace-entry.ts';
import type { Workspace } from './workspace.svelte.ts';

/** Where a reference leads. The app hands it in: it has the address bar. */
export interface ReferencePlaces {
  /** The address of what is named; none where the app has no screen for it. */
  href(linked: LinkedBlock): string | undefined;
  /** Shows what is named. */
  open(linked: LinkedBlock): void;
  /** The identifier of the card or the page an address of this workspace names. */
  named(address: string): string | undefined;
}

/** How long a search waits for the next letter before it asks. */
const SEARCH_WAIT_MS = 150;
/** How long what could not be asked waits before it is asked again, the first time. */
const RETRY_FIRST_MS = 5_000;
/** The longest wait between two tries of what could not be asked. */
const RETRY_LONGEST_MS = 60_000;

/** The identifiers asked together in one turn, and the answer they wait for. */
interface Batch {
  workspaceId: string;
  session: number;
  workspaceEpoch: number;
  ids: string[];
  answered: Promise<void>;
}

interface ReadStamp {
  readonly session: number;
  readonly workspaceEpoch: number;
  readonly asked: number;
}

const plainSet = <T>(values?: Iterable<T>): Set<T> => new Set(values);

export class ReferenceTitles {
  readonly #workspace: Workspace;
  places = $state.raw<ReferencePlaces>();
  readonly #known = new SvelteMap<string, LinkedBlock | null>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- in-flight batch promises, not read in templates
  readonly #pending = new Map<string, Promise<void>>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- unsubscribe callbacks, not read in templates
  readonly #watched = new Map<string, () => void>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- per-workspace eviction epochs, not read in templates
  readonly #workspaceEpochs = new Map<string, number>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- workspaces with stamped requests, not read in templates
  readonly #stampedWorkspaces = new Set<string>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- last sidebar container sets, not read in templates
  readonly #allowedContainers = new Map<string, Set<string>>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- per-container eviction ticks, not read in templates
  readonly #containerEvictedAt = new Map<string, number>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- per-key change ticks, not read in templates
  readonly #changedAt = new Map<string, number>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- retry queue, not read in templates
  readonly #unanswered = new Set<string>();
  #syncedContainers: readonly unknown[] | undefined;
  #batch: Batch | undefined;
  #following = false;
  #stopSelf: (() => void) | undefined;
  #session = 0;
  #searches = 0;
  #latest: Promise<LinkedBlock[]> = Promise.resolve([]);
  #entered: string | undefined;
  #ticks = 0;
  #retryWait = RETRY_FIRST_MS;
  #retry: ReturnType<typeof setTimeout> | undefined;

  constructor(workspace: Workspace) {
    this.#workspace = workspace;
    this.#syncAllowedHere(workspace.info?.id ?? '');
    workspace.onClose(() => {
      this.close();
    });
  }

  #epochOf(workspaceId: string): number {
    return this.#workspaceEpochs.get(workspaceId) ?? 0;
  }

  #stamp(wsId: string, session = this.#session, epoch = this.#epochOf(wsId)): ReadStamp {
    if (wsId) this.#stampedWorkspaces.add(wsId);
    return { session, workspaceEpoch: epoch, asked: this.#tick() };
  }

  #isValid(workspaceId: string, session: number, workspaceEpoch: number): boolean {
    return session === this.#session && workspaceEpoch === this.#epochOf(workspaceId);
  }

  #syncAllowedHere(workspaceId: string): void {
    const { containers, entered, info } = this.#workspace;
    if (!workspaceId || entered !== 'ready' || info?.id !== workspaceId) return;
    if (this.#syncedContainers === containers && this.#allowedContainers.has(workspaceId)) return;
    this.#syncedContainers = containers;
    const known = this.#allowedContainers.get(workspaceId) ?? plainSet<string>();
    this.#allowedContainers.set(workspaceId, known);
    for (const one of containers) known.add(one.id);
  }

  /** Stops all container/self subscriptions, pending retry timers, and cached titles on close. */
  close(): void {
    this.#stopSelf?.();
    [this.#stopSelf, this.#following, this.#syncedContainers] = [undefined, false, undefined];
    this.#unwatchAll();
    clearTimeout(this.#retry);
    [this.#retry, this.#batch, this.#entered] = [undefined, undefined, undefined];
    this.#session += 1;
    this.#ticks += 1;
    this.#searches += 1;
    this.#latest = Promise.resolve([]);
    const state = [this.#workspaceEpochs, this.#stampedWorkspaces, this.#allowedContainers];
    const cache = [this.#containerEvictedAt, this.#pending, this.#known, this.#changedAt];
    for (const col of [...state, ...cache, this.#unanswered]) col.clear();
  }

  /** Purges cached reference titles, pending reads, and watches for `workspaceId` on access loss. */
  evictWorkspace(workspaceId: string): void {
    this.#workspaceEpochs.set(workspaceId, this.#epochOf(workspaceId) + 1);
    this.#stampedWorkspaces.delete(workspaceId);
    this.#allowedContainers.delete(workspaceId);
    if (this.#batch?.workspaceId === workspaceId) this.#batch = undefined;
    const prefix = `${workspaceId}/`;
    for (const col of [this.#pending, this.#known, this.#changedAt, this.#unanswered]) {
      for (const key of [...col.keys()]) if (key.startsWith(prefix)) col.delete(key);
    }
    if (this.#entered === workspaceId) {
      this.#syncedContainers = undefined;
      this.#unwatchAll();
    }
  }

  /** Purges cached reference titles and watches for `containerId` when it is removed. */
  evictContainer(containerId: string): void {
    this.#watched.get(containerId)?.();
    this.#watched.delete(containerId);
    for (const set of this.#allowedContainers.values()) set.delete(containerId);
    const tick = this.#tick();
    this.#containerEvictedAt.set(containerId, tick);
    for (const [key, linked] of [...this.#known]) {
      if (linked?.containerId === containerId) {
        this.#changedAt.set(key, tick);
        this.#known.set(key, null);
      }
    }
  }

  /** Prunes cached titles and pending reads for workspaces that are closed or removed. */
  pruneWorkspaces(workspaces: readonly WorkspaceInfo[]): void {
    const allowed = plainSet(workspaces.filter(isOpen).map((one) => one.id));
    const dropped = plainSet<string>();
    const check = (wsId: string | undefined): void => {
      if (wsId && !allowed.has(wsId)) dropped.add(wsId);
    };
    for (const wsId of [...this.#stampedWorkspaces, ...this.#allowedContainers.keys()]) check(wsId);
    for (const key of [...this.#known.keys(), ...this.#pending.keys(), ...this.#unanswered]) {
      const slash = key.indexOf('/');
      check(slash >= 0 ? key.slice(0, slash) : '');
    }
    check(this.#entered);
    for (const wsId of dropped) this.evictWorkspace(wsId);
  }

  /**
   * Evicts containers in `previous − allowed` when the sidebar refreshes:
   * diffing against the last sidebar set preserves open template boards and
   * courses (which `workspace.containers` omits) across `resync` while still
   * tearing down containers removed from the sidebar.
   */
  pruneContainers(workspaceId: string, allowed: ReadonlySet<string>): void {
    const previous = this.#allowedContainers.get(workspaceId);
    this.#allowedContainers.set(workspaceId, plainSet(allowed));
    if (this.#workspace.info?.id === workspaceId)
      this.#syncedContainers = this.#workspace.containers;
    if (!previous) return;
    for (const id of [...previous]) if (!allowed.has(id)) this.evictContainer(id);
  }

  /** Active workspace scope; re-entering a workspace refreshes known titles and drops prior watches. */
  #here(): string {
    const id = this.#workspace.info?.id ?? '';
    if (id !== this.#entered) this.#syncedContainers = undefined;
    this.#syncAllowedHere(id);
    if (id === this.#entered) return id;
    const back = this.#entered !== undefined;
    this.#entered = id;
    if (back) {
      // Out of the drawing that noticed: following and unfollowing are no part of it.
      queueMicrotask(() => {
        this.#unwatchAll();
        void this.#ask(this.#knownHere(() => true));
      });
    }
    return id;
  }

  /**
   * What a reference shows: `undefined` while it is being asked (it is asked
   * by this), `null` for what the reader may not see. Read in an effect, it
   * runs again when the answer comes and whenever what it shows changes.
   */
  of(id: string): LinkedBlock | null | undefined {
    const key = `${this.#here()}/${id}`;
    if (!this.#known.has(key)) {
      void this.#ask([id]);
      return undefined;
    }
    const linked = this.#known.get(key);
    // What is drawn follows its board, from out of the drawing that reads it.
    if (linked && !this.#watched.has(linked.containerId)) {
      const { containerId } = linked;
      queueMicrotask(() => {
        this.#watch(containerId);
      });
    }
    return linked;
  }

  /** Whether the reader may see what the identifier names, asked if it is not known. */
  async seen(id: string): Promise<boolean> {
    const key = `${this.#here()}/${id}`;
    if (!this.#known.has(key)) await this.#ask([id]);
    return (this.#known.get(key) ?? null) !== null;
  }

  /** What names the block, a page of it; what is read is known from then on. */
  async to(blockId: string, paging?: Paging): Promise<LinkedBlock[]> {
    const workspaceId = this.#here();
    const stamp = this.#stamp(workspaceId);
    try {
      const found = await this.#workspace.backend.references.to(workspaceId, blockId, paging);
      this.#learn(workspaceId, found, stamp);
      return found;
    } catch (error) {
      this.#failed(error);
      throw error;
    }
  }

  /** Searches referenceable blocks matching `term` (debounced; empty query uses recent board cards). */
  search(term: string, board?: Pick<BoardStore, 'realCards'>): Promise<LinkedBlock[]> {
    this.#searches += 1;
    const mine = this.#searches;
    const workspaceId = this.#here();
    const found = (async (): Promise<LinkedBlock[]> => {
      if (term.trim() === '' && board) {
        const recent = recentLinkedCards(board.realCards);
        this.#learn(workspaceId, recent, this.#stamp(workspaceId));
        return recent;
      }
      await new Promise((resolve) => setTimeout(resolve, SEARCH_WAIT_MS));
      if (mine !== this.#searches) return this.#latest;
      try {
        const stamp = this.#stamp(workspaceId);
        const blocks = await this.#workspace.backend.references.search(workspaceId, term);
        this.#learn(workspaceId, blocks, stamp);
        return mine === this.#searches ? blocks : await this.#latest;
      } catch (error) {
        this.#failed(error);
        return [];
      }
    })();
    this.#latest = found;
    return found;
  }

  /** Cards of `board` (excluding `around`) matching `#` input `typed`. */
  onBoard(typed: string, board: Pick<BoardStore, 'realCards'>, around?: string): LinkedBlock[] {
    const workspaceId = this.#here();
    const others = board.realCards.filter((card) => card.id !== around);
    const found = cardsNamed(others, typed).map(linkedOfCard);
    this.#learn(workspaceId, found, this.#stamp(workspaceId));
    return found;
  }

  #failed(error: unknown): void {
    // A session that is over signs out, whichever workspace is shown by then.
    if (isBackendError(error) && error.status === 401) this.#workspace.report('load', error);
    else if (!isBackendError(error)) console.error(error);
  }

  /** A new moment, after everything heard so far. */
  #tick(): number {
    return ++this.#ticks;
  }

  #learn(workspaceId: string, blocks: readonly LinkedBlock[], stamp: ReadStamp): void {
    for (const linked of blocks) this.#set(workspaceId, linked.id, linked, stamp);
  }

  /** Holds what was answered for `stamp`, unless evicted or superseded by a newer change. */
  #set(workspaceId: string, id: string, linked: LinkedBlock | null, stamp: ReadStamp): void {
    if (!this.#isValid(workspaceId, stamp.session, stamp.workspaceEpoch)) return;
    const key = `${workspaceId}/${id}`;
    if ((this.#changedAt.get(key) ?? 0) > stamp.asked) return;
    if (linked && (this.#containerEvictedAt.get(linked.containerId) ?? 0) > stamp.asked) {
      this.#known.set(key, null);
      return;
    }
    this.#known.set(key, linked);
  }

  #watch(containerId: string): void {
    if (this.#watched.has(containerId)) return;
    this.#watched.set(
      containerId,
      this.#workspace.backend.watchContainer(containerId, (change) => {
        this.#heard(change);
      }),
    );
  }

  #unwatchAll(): void {
    for (const stop of this.#watched.values()) stop();
    this.#watched.clear();
  }

  /** Asks for the identifiers that are not being asked, with all that is asked this turn. */
  #ask(ids: readonly string[]): Promise<void> {
    const wsId = this.#here();
    const [s, epoch] = [this.#session, this.#epochOf(wsId)];
    this.#follow();
    const waited: Promise<void>[] = [];
    for (const id of ids) {
      const key = `${wsId}/${id}`;
      const asked = this.#pending.get(key);
      if (asked) {
        waited.push(asked);
        continue;
      }
      let batch = this.#batch;
      if (batch?.workspaceId !== wsId || batch.session !== s || batch.workspaceEpoch !== epoch) {
        if (wsId) this.#stampedWorkspaces.add(wsId);
        const made: Batch = {
          workspaceId: wsId,
          session: s,
          workspaceEpoch: epoch,
          ids: [],
          answered: Promise.resolve(),
        };
        made.answered = Promise.resolve().then(() => {
          if (this.#batch === made) this.#batch = undefined;
          return this.#read(made);
        });
        this.#batch = batch = made;
      }
      batch.ids.push(id);
      this.#pending.set(key, batch.answered);
      waited.push(batch.answered);
    }
    return Promise.all(waited).then(() => undefined);
  }

  async #read(batch: Batch): Promise<void> {
    const { workspaceId, session, workspaceEpoch, ids, answered } = batch;
    let start = 0;
    try {
      for (; start < ids.length; start += REFERENCES_AT_ONCE) {
        if (!this.#isValid(workspaceId, session, workspaceEpoch)) return;
        const part = ids.slice(start, start + REFERENCES_AT_ONCE);
        const stamp = this.#stamp(workspaceId, session, workspaceEpoch);
        const found = await this.#workspace.backend.references.resolve(workspaceId, part);
        if (!this.#isValid(workspaceId, session, workspaceEpoch)) return;
        for (const id of part) {
          this.#set(workspaceId, id, found.find((linked) => linked.id === id) ?? null, stamp);
        }
      }
      this.#retryWait = RETRY_FIRST_MS;
    } catch (error) {
      if (!this.#isValid(workspaceId, session, workspaceEpoch)) return;
      this.#failed(error);
      const again = !isBackendError(error) || error.status >= 500;
      this.#notAnswered(batch, ids.slice(start), again);
    } finally {
      for (const id of ids) {
        const key = `${workspaceId}/${id}`;
        if (this.#pending.get(key) === answered) this.#pending.delete(key);
      }
    }
  }

  /** Marks unanswered IDs as unseen and schedules exponential-backoff retry for transient errors. */
  #notAnswered(batch: Batch, ids: readonly string[], again: boolean): void {
    const { workspaceId, session, workspaceEpoch } = batch;
    if (!this.#isValid(workspaceId, session, workspaceEpoch)) return;
    const stamp = this.#stamp(workspaceId, session, workspaceEpoch);
    for (const id of ids) {
      const key = `${workspaceId}/${id}`;
      if (!this.#known.has(key)) this.#set(workspaceId, id, null, stamp);
      if (again) this.#unanswered.add(key);
    }
    if (!again || this.#retry !== undefined) return;
    const wait = this.#retryWait;
    this.#retryWait = Math.min(wait * 2, RETRY_LONGEST_MS);
    this.#retry = setTimeout(() => {
      this.#retry = undefined;
      const prefix = `${this.#here()}/`;
      const ids = [...this.#unanswered]
        .filter((key) => key.startsWith(prefix))
        .map((key) => key.slice(prefix.length));
      this.#unanswered.clear();
      void this.#ask(ids);
    }, wait);
  }

  /** The identifiers known in the workspace entered that `wanted` picks. */
  #knownHere(wanted: (linked: LinkedBlock | null) => boolean): string[] {
    const prefix = `${this.#here()}/`;
    return [...this.#known]
      .filter(([key, linked]) => key.startsWith(prefix) && wanted(linked))
      .map(([key]) => key.slice(prefix.length));
  }

  /** Follows what is the reader's own: a connection that is back, a board that came into sight. */
  #follow(): void {
    if (this.#following) return;
    this.#following = true;
    this.#stopSelf = this.#workspace.backend.watchSelf((change) => {
      if (change.kind === 'resync') void this.#ask(this.#knownHere(() => true));
      else if (change.kind === 'container') void this.#ask(this.#knownHere((linked) => !linked));
      // A board the reader is taken off.
      else if (change.kind === 'containerDeleted') this.#heard(change);
    });
  }

  /** A change of a board that something known is on. */
  #heard(change: Change): void {
    const wsId = this.#here();
    if (change.kind === 'blocks' || change.kind === 'pages' || change.kind === 'units') {
      const numOf = (id: string): number | undefined => this.#known.get(`${wsId}/${id}`)?.number;
      for (const linked of linkedBlocksOfChange(change, numOf)) {
        const key = `${wsId}/${linked.id}`;
        if (!this.#held(key)) continue;
        this.#changedAt.set(key, this.#tick());
        this.#known.set(key, linked);
      }
    } else if (change.kind === 'blocksDeleted') {
      for (const id of change.blockIds) this.#unsee(`${wsId}/${id}`);
      // A page or chapter goes with those below it, and only it is told of: the rest are asked.
      const isNested = (l: LinkedBlock | null): boolean =>
        (l?.kind === 'page' || l?.kind === 'unit') && l.containerId === change.containerId;
      const nested = this.#knownHere(isNested);
      if (nested.length > 0) void this.#ask(nested);
    } else if (change.kind === 'containerDeleted') {
      for (const id of this.#knownHere((l) => l?.containerId === change.containerId)) {
        this.#unsee(`${wsId}/${id}`);
      }
    }
  }

  /** Whether the entry is known or being asked: a change of it is newer than an answer on the way. */
  #held(key: string): boolean {
    return this.#known.has(key) || this.#pending.has(key);
  }

  #unsee(key: string): void {
    if (!this.#held(key) || this.#known.get(key) === null) return;
    this.#changedAt.set(key, this.#tick());
    this.#known.set(key, null);
  }
}

const titles = new WeakMap<Workspace, ReferenceTitles>();

/** Existing reference-title cache for `workspace`, without allocating one if unused. */
export function peekReferenceTitles(workspace: Workspace): ReferenceTitles | undefined {
  return titles.get(workspace);
}

/** What the references shown in a workspace name: one for all its screens. */
export function referenceTitles(workspace: Workspace): ReferenceTitles {
  const held = titles.get(workspace) ?? new ReferenceTitles(workspace);
  titles.set(workspace, held);
  return held;
}
