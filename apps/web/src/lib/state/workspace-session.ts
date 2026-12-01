/**
 * Session lifecycle, error/closing recovery, and cache eviction coordinator for
 * `Workspace` (`workspace.svelte.ts`).
 */
import {
  isBackendError,
  sessionOver,
  type AccountSettings,
  type Change,
  type WorkspaceInfo,
} from './backend.ts';
import type { BoardStore } from './board.svelte.ts';
import { peekEmbeddedBoards } from './embedded-board.svelte.ts';
import { peekReferenceTitles } from './reference-titles.svelte.ts';
import type { SidebarWrites } from './sidebar-writes.ts';
import { WorkspaceCaches, type AccessLossEffects, type CacheLimits } from './workspace-caches.ts';
import * as entry from './workspace-entry.ts';
import { isOwnSpace, type ProblemAction } from './workspace-types.ts';
import {
  buildVisitHost,
  enterWorkspaceVisit,
  refreshVisitSidebar,
  rememberVisit,
  type WorkspaceVisitHost,
} from './workspace-visit.ts';
import type { Workspace } from './workspace.svelte.ts';

function dropWorkspaceAccess(store: Workspace, workspaceId: string): void {
  peekEmbeddedBoards(store)?.evictWorkspace(workspaceId);
  peekReferenceTitles(store)?.evictWorkspace(workspaceId);
  store.transfers.dismissWorkspace(workspaceId);
}

function buildAccessLossEffects(store: Workspace): AccessLossEffects {
  return {
    clear() {
      peekEmbeddedBoards(store)?.clear();
      peekReferenceTitles(store)?.close();
    },
    dropWorkspace(workspaceId: string) {
      dropWorkspaceAccess(store, workspaceId);
    },
    dropOrg(workspaces: readonly WorkspaceInfo[], orgId: string) {
      for (const one of workspaces) {
        if (one.orgId === orgId) dropWorkspaceAccess(store, one.id);
      }
    },
    dropPersonal(workspaces: readonly WorkspaceInfo[]) {
      for (const one of workspaces) {
        if (isOwnSpace(one)) dropWorkspaceAccess(store, one.id);
      }
    },
    evictContainer(containerId: string) {
      peekEmbeddedBoards(store)?.evictContainer(containerId);
      peekReferenceTitles(store)?.evictContainer(containerId);
    },
    pruneWorkspaces(workspaces: readonly WorkspaceInfo[]) {
      peekEmbeddedBoards(store)?.pruneWorkspaces(workspaces);
      peekReferenceTitles(store)?.pruneWorkspaces(workspaces);
      const allowed = new Set(workspaces.filter(entry.isOpen).map((one) => one.id));
      store.transfers.pruneWorkspaces(allowed);
    },
    pruneContainers(workspaceId: string, allowed: ReadonlySet<string>) {
      peekEmbeddedBoards(store)?.pruneContainers(workspaceId, allowed);
      peekReferenceTitles(store)?.pruneContainers(workspaceId, allowed);
    },
  };
}

export class WorkspaceSession {
  readonly #store: Workspace;
  readonly #takeSettings: (settings: AccountSettings) => void;
  readonly #applyChange: (change: Change) => void;
  readonly caches: WorkspaceCaches<BoardStore>;
  readonly #visit: WorkspaceVisitHost<BoardStore>;

  #stopWatching: (() => void) | undefined;
  readonly #disposers = new Set<() => void>();
  #problemCount = 0;
  #entering = 0;
  #refreshing = 0;
  #sessionGen = 0;
  #visitEvictionGen = 0;
  #enteringWorkspaceId: string | undefined;
  #pendingResync = false;
  #cacheableVisit = false;

  readonly clearCacheable = (): void => {
    this.#cacheableVisit = false;
  };

  constructor(
    store: Workspace,
    cacheLimits: CacheLimits | undefined,
    sidebarWrites: SidebarWrites,
    takeSettings: (settings: AccountSettings) => void,
    applyChange: (change: Change) => void,
  ) {
    this.#store = store;
    this.#takeSettings = takeSettings;
    this.#applyChange = applyChange;
    this.caches = new WorkspaceCaches<BoardStore>(cacheLimits, buildAccessLossEffects(store));
    this.#visit = buildVisitHost(store, this.caches, sidebarWrites, {
      sessionGen: () => this.#sessionGen,
      nextEntering: () => ++this.#entering,
      currentEntering: () => this.#entering,
      nextRefreshing: () => ++this.#refreshing,
      currentRefreshing: () => this.#refreshing,
      visitEvictionGen: () => this.#visitEvictionGen,
      enteringWorkspaceId: () => this.#enteringWorkspaceId,
      setEnteringWorkspaceId: (id) => (this.#enteringWorkspaceId = id),
      pendingResync: () => this.#pendingResync,
      setPendingResync: (pending) => (this.#pendingResync = pending),
      cacheableVisit: () => this.#cacheableVisit,
      setCacheableVisit: (cacheable) => (this.#cacheableVisit = cacheable),
      leave: this.leave.bind(this),
    });
  }

  onClose(dispose: () => void): () => void {
    this.#disposers.add(dispose);
    return () => void this.#disposers.delete(dispose);
  }

  refresh(): Promise<void> {
    return refreshVisitSidebar(this.#visit);
  }

  async load(
    workspaceId?: string,
    leaves?: (settings: AccountSettings) => boolean,
    preferred?: () => string | undefined,
  ): Promise<void> {
    const store = this.#store;
    const session = ++this.#sessionGen;
    this.#entering += 1;
    this.#refreshing += 1;
    this.caches.clear();
    this.leave(undefined, false);
    store.workspaces = [];
    store.status = 'loading';
    try {
      const [me, workspaces, settings, retentionDays] = await Promise.all([
        store.backend.me(),
        store.backend.workspaces(),
        store.backend.settings(),
        store.backend.trashRetentionDays().catch(() => 30),
      ]);
      if (session !== this.#sessionGen) return;
      store.me = me;
      store.workspaces = workspaces;
      store.trashRetentionDays = retentionDays;
      this.#takeSettings(settings);
      if (leaves?.(settings)) return;
      this.#stopWatching?.();
      this.#stopWatching = store.backend.watchSelf(this.#applyChange);
      const chosen = workspaceId ?? preferred?.() ?? store.firstChoice();
      if (chosen === undefined) this.leave(undefined, false);
      else await enterWorkspaceVisit(this.#visit, chosen, true);
      if (session === this.#sessionGen) store.status = 'ready';
    } catch (error) {
      if (session !== this.#sessionGen) return;
      const over = sessionOver(error);
      if (over) {
        this.#over(over);
        return;
      }
      store.status = 'failed';
      this.report('load', error);
    }
  }

  async enter(workspaceId: string, again = false): Promise<void> {
    const store = this.#store;
    if (!again && store.asked === workspaceId && store.entered !== 'failed') return;
    const [turn, session] = [this.#entering + 1, this.#sessionGen];
    try {
      await enterWorkspaceVisit(this.#visit, workspaceId, again);
    } catch (error) {
      if (session !== this.#sessionGen || this.ends(error, true) || turn !== this.#entering) return;
      store.entered = 'failed';
      this.report('load', error);
    }
  }

  async reloadWorkspaces(): Promise<void> {
    const session = this.#sessionGen;
    try {
      const workspaces = await this.#store.backend.workspaces();
      if (session !== this.#sessionGen) return;
      this.#store.workspaces = workspaces;
      this.pruneWorkspaces();
    } catch (error) {
      if (session === this.#sessionGen) this.ends(error);
    }
  }

  leave(asked: string | undefined, cache = false): void {
    const store = this.#store;
    const leavingId = store.info?.id;
    if (cache) {
      rememberVisit(this.#visit);
      this.closeBoard();
    } else {
      this.#dropActiveContainers();
      if (leavingId !== undefined) dropWorkspaceAccess(store, leavingId);
    }
    [this.#cacheableVisit, this.#pendingResync] = [false, false];
    store.undo.clear();
    [store.asked, store.info, store.closed, store.entered] = [asked, undefined, undefined, 'none'];
    [store.users, store.workspaceUsers, store.containers, store.categories] = [[], [], [], []];
  }

  #dropActiveContainers(): void {
    const store = this.#store;
    const active = store.activeContainer;
    store.activeContainer = undefined;
    if (active && active !== store.board) active.close();
    this.caches.dropBoard(store);
    peekEmbeddedBoards(store)?.clear();
  }

  #over(status: 'signedOut' | 'leaving'): void {
    this.#sessionGen += 1;
    this.#store.status = status;
    this.leave(undefined, false);
    this.#store.workspaces = [];
    this.close();
  }

  close(): void {
    [this.#entering, this.#refreshing, this.#pendingResync, this.#enteringWorkspaceId] = [
      this.#entering + 1,
      this.#refreshing + 1,
      false,
      undefined,
    ];
    this.#stopWatching?.();
    this.#stopWatching = undefined;
    this.#dropActiveContainers();
    this.caches.clear();
    this.#store.transfers.clear();
    for (const dispose of [...this.#disposers]) dispose();
  }

  report(action: ProblemAction, error: unknown): void {
    const store = this.#store;
    if (this.ends(error, action === 'load')) return;
    if (isBackendError(error) && error.status === 403) {
      if (store.info) {
        this.#cacheableVisit = false;
        this.caches.workspaces.delete(store.info.id);
      }
      if (store.board) this.caches.boards.delete(store.board.boardId, store.board);
    }
    this.#problemCount += 1;
    store.problems = [
      ...store.problems,
      { id: this.#problemCount, action, error: isBackendError(error) ? error : undefined },
    ];
    if (error !== undefined && !isBackendError(error)) console.error(error);
  }

  ends(error: unknown, reading = false): boolean {
    const store = this.#store;
    const closing = entry.closedBy(store.workspaces, store.info, error);
    if (closing) {
      if (reading && store.showing && closing.entered === 'password') return true;
      this.caches.evictForClosing(store, error, closing);
      store.workspaces = closing.workspaces;
      if (!closing.closed) return true;
      this.#entering += 1;
      this.leave(store.asked, false);
      [store.closed, store.entered] = [closing.closed, closing.entered];
      return true;
    }
    const over = sessionOver(error);
    if (over) this.#over(over);
    return over !== undefined;
  }

  closeBoard(): void {
    const store = this.#store;
    const wasBoard = store.board;
    this.caches.parkBoard(store);
    if (wasBoard && store.activeContainer === wasBoard) store.activeContainer = undefined;
  }

  #invalidateVisit(): void {
    this.#visitEvictionGen += 1;
    this.#refreshing += 1;
    this.#cacheableVisit = false;
    this.#store.board?.markEvicted();
  }

  evictWorkspace(workspaceId: string): void {
    const store = this.#store;
    if (store.info?.id === workspaceId || this.#enteringWorkspaceId === workspaceId) {
      this.#invalidateVisit();
    }
    this.caches.evictWorkspace(workspaceId, store.board);
  }

  evictOrg(orgId: string): void {
    const store = this.#store;
    const entering = store.workspaces.find((one) => one.id === this.#enteringWorkspaceId);
    if (store.info?.orgId === orgId || entering?.orgId === orgId) this.#invalidateVisit();
    this.caches.evictOrg(store.workspaces, orgId, store.board);
  }

  evictContainer(containerId: string): void {
    this.caches.evictContainer(containerId, this.#store.board);
  }

  pruneWorkspaces(): void {
    const store = this.#store;
    const current = store.info && store.workspaces.find((one) => one.id === store.info?.id);
    if (store.info && (!current || !entry.isOpen(current))) this.#invalidateVisit();
    this.caches.pruneWorkspaces(store.workspaces, store.board);
  }

  rememberedWikiPage(wikiId: string): string | undefined {
    const { me, info } = this.#store;
    return me && info ? this.caches.wikis.get(me.id, info.id, wikiId) : undefined;
  }

  rememberWikiPage(wikiId: string, pageId: string): void {
    const { me, info } = this.#store;
    if (me && info) this.caches.wikis.set(me.id, info.id, wikiId, pageId);
  }

  forgetWikiPage(wikiId: string, pageId?: string): void {
    if (pageId === undefined) this.caches.wikis.delete(wikiId);
    else this.caches.wikis.deletePage(wikiId, pageId);
  }
}
