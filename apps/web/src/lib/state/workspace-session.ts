/**
 * Session lifecycle, error/closing recovery, and cache eviction coordinator for
 * `Workspace` (`workspace.svelte.ts`).
 */
import { DEFAULT_ACCOUNT_SETTINGS } from '../logic/account-settings.ts';

import {
  isBackendError,
  isProcessingSuspended,
  sessionOver,
  type AccountSettings,
  type Change,
  type WorkspaceInfo,
} from './backend.ts';
import type { BoardStore } from './board.svelte.ts';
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
  store.embeddedBoards?.evictWorkspace(workspaceId);
  peekReferenceTitles(store)?.evictWorkspace(workspaceId);
  store.transfers.dismissWorkspace(workspaceId);
}

function readBootstrapWorkspaces(backend: Workspace['backend']) {
  return backend.workspaces().then(
    (workspaces) => ({ workspaces, suspended: false }),
    (error: unknown) => {
      if (isProcessingSuspended(error))
        return { workspaces: [] as WorkspaceInfo[], suspended: true };
      throw error;
    },
  );
}

function readBootstrapSettings(backend: Workspace['backend']) {
  return backend.settings().then(
    (settings) => ({ settings, suspended: false }),
    (error: unknown) => {
      if (isProcessingSuspended(error)) {
        return { settings: { ...DEFAULT_ACCOUNT_SETTINGS }, suspended: true };
      }
      throw error;
    },
  );
}

function readBootstrapRetention(backend: Workspace['backend']) {
  return backend.trashRetentionDays().then(
    (days) => ({ days, suspended: false }),
    (error: unknown) => ({ days: 30, suspended: isProcessingSuspended(error) }),
  );
}

function buildAccessLossEffects(store: Workspace): AccessLossEffects {
  return {
    clear() {
      store.embeddedBoards?.clear();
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
      store.embeddedBoards?.evictContainer(containerId);
      peekReferenceTitles(store)?.evictContainer(containerId);
    },
    pruneWorkspaces(workspaces: readonly WorkspaceInfo[]) {
      store.embeddedBoards?.pruneWorkspaces(workspaces);
      peekReferenceTitles(store)?.pruneWorkspaces(workspaces);
      const allowed = new Set(workspaces.filter(entry.isOpen).map((one) => one.id));
      store.transfers.pruneWorkspaces(allowed);
    },
    pruneContainers(workspaceId: string, allowed: ReadonlySet<string>) {
      store.embeddedBoards?.pruneContainers(workspaceId, allowed);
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
  /** Turned by each board asked for, the board closed, and the containers dropped. */
  #boardTurn = 0;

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

  async #readSessionBootstrap(session: number): Promise<
    | {
        me: NonNullable<Workspace['me']>;
        workspaces: WorkspaceInfo[];
        settings: AccountSettings;
        retentionDays: number;
      }
    | undefined
  > {
    const { backend } = this.#store;
    let [me, workspacesRes, settingsRes, retentionRes] = await Promise.all([
      backend.me(),
      readBootstrapWorkspaces(backend),
      readBootstrapSettings(backend),
      readBootstrapRetention(backend),
    ]);
    if (session !== this.#sessionGen) return undefined;
    const anyBlocked = workspacesRes.suspended || settingsRes.suspended || retentionRes.suspended;
    const anyAllowed = !workspacesRes.suspended || !settingsRes.suspended;
    if (
      (anyBlocked && !me.processingSuspendedAt) ||
      (Boolean(me.processingSuspendedAt) && anyAllowed)
    ) {
      const refreshed = await backend.me();
      if (session !== this.#sessionGen) return undefined;
      me = refreshed;
      if (!me.processingSuspendedAt) {
        [workspacesRes, settingsRes, retentionRes] = await Promise.all([
          workspacesRes.suspended
            ? readBootstrapWorkspaces(backend)
            : Promise.resolve(workspacesRes),
          settingsRes.suspended ? readBootstrapSettings(backend) : Promise.resolve(settingsRes),
          retentionRes.suspended ? readBootstrapRetention(backend) : Promise.resolve(retentionRes),
        ]);
        if (session !== this.#sessionGen) return undefined;
        if (workspacesRes.suspended || settingsRes.suspended || retentionRes.suspended) {
          const rechecked = await backend.me();
          if (session !== this.#sessionGen) return undefined;
          me = rechecked;
          if (!me.processingSuspendedAt) {
            const [workspaces, settings, retention] = await Promise.all([
              workspacesRes.suspended
                ? backend.workspaces()
                : Promise.resolve(workspacesRes.workspaces),
              settingsRes.suspended ? backend.settings() : Promise.resolve(settingsRes.settings),
              retentionRes.suspended
                ? readBootstrapRetention(backend)
                : Promise.resolve(retentionRes),
            ]);
            if (session !== this.#sessionGen) return undefined;
            workspacesRes = { workspaces, suspended: false };
            settingsRes = { settings, suspended: false };
            retentionRes = retention;
          }
        }
      }
    }
    const suspended = Boolean(me.processingSuspendedAt);
    return {
      me,
      workspaces: suspended ? [] : workspacesRes.workspaces,
      settings: suspended ? { ...DEFAULT_ACCOUNT_SETTINGS } : settingsRes.settings,
      retentionDays: retentionRes.days,
    };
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
      const bootstrap = await this.#readSessionBootstrap(session);
      if (!bootstrap || session !== this.#sessionGen) return;
      const { me, workspaces, settings, retentionDays } = bootstrap;
      store.me = me;
      store.workspaces = workspaces;
      store.trashRetentionDays = retentionDays;
      this.#takeSettings(settings);
      if (leaves?.(settings)) return;
      this.#stopWatching?.();
      if (!me.processingSuspendedAt) {
        this.#stopWatching = store.backend.watchSelf(this.#applyChange);
        const chosen = workspaceId ?? preferred?.() ?? store.firstChoice();
        if (chosen === undefined) this.leave(undefined, false);
        else await enterWorkspaceVisit(this.#visit, chosen, true);
      } else {
        this.leave(undefined, false);
      }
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
    this.#boardTurn += 1;
    const store = this.#store;
    const active = store.activeContainer;
    store.activeContainer = undefined;
    if (active && active !== store.board) active.close();
    this.caches.dropBoard(store);
    store.embeddedBoards?.clear();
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

  /** A board asked for (`Workspace.openBoard`): its turn. */
  askBoard(): number {
    this.#boardTurn += 1;
    return this.#boardTurn;
  }
  /** Whether the board asked for at `turn` is still the one wanted: nothing turned since. */
  stillAsked(turn: number): boolean {
    return turn === this.#boardTurn;
  }
  closeBoard(): void {
    this.#boardTurn += 1;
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
