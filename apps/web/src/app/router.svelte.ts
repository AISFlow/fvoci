/**
 * The address bar: which workspace, board, view and card are shown.
 *
 * Pure route parsing and formatting live in `route-path.ts`, and pure
 * `history.state` encoding lives in `route-history-state.ts`; this module holds
 * the reactive `Router` synced with `history` and `popstate`.
 */
import { takeFragmentToken, takeInviteToken } from '$lib/fragment-token.ts';
import {
  afterOwnSteps,
  onBeforeOverlayPush,
  overlayDepth,
  releaseOverlayEntries,
  stepBack,
  stepBackThen,
} from '$lib/layout/back.svelte.ts';
import { buildUrl, type ContainerPlace } from '$lib/logic/urls.ts';

import {
  boardSearchPatch,
  buildRouteHistoryState,
  DeferredBoardSearch,
  DIARY_OPEN_YEAR_STATE,
  DIARY_REACH_STATE,
  ENTRY_KEY_STATE,
  fragmentScopeOf,
  nextEntryKey,
  normalizeDiaryReach,
  normalizeDiaryYear,
  readRouteHistoryState,
  readStringField,
  readYearField,
  safePatchCurrentHistoryState,
  samePathDiaryPatch,
  SEARCH_STAMP_DELAY,
  stampInitialHistoryEntry,
  transitionRouteHistoryState,
  WORKSPACE_STATE,
  WORKSPACE_USER_STATE,
  type PendingSearchStamp,
  type RouteHistorySnapshot,
  type RouteTransitionOptions,
} from './route-history-state.ts';
import {
  isSharedRoute,
  NOWHERE,
  parseRoute,
  placeRoute,
  routePath,
  sameRoute,
  settled,
  type CourseTab,
  type Route,
  type RouteTarget,
} from './route-path.ts';

export * from './route-path.ts';

export class Router {
  readonly basePath: string;
  route = $state.raw<Route>(NOWHERE);
  /** Invitation token captured and stripped from `/invite/<token>` once on route settlement. */
  invitation = $state('');
  /** One-time `#token` captured on auth screens; fresh object per opening remounts `{#key}`. */
  fragment = $state.raw<{ readonly token: string }>({ token: '' });
  /** Workspace ID recorded on the current non-workspace route entry (`/today`, `/me/time`). */
  historyWorkspaceId = $state<string | undefined>(undefined);
  /** Account ID that recorded `historyWorkspaceId`, to prevent cross-account restoration. */
  historyWorkspaceUserId = $state<string | undefined>(undefined);
  /** View search query preserved on the current board history entry. */
  boardSearch = $state('');
  /** Account ID that recorded `boardSearch` (`undefined` on public shared links). */
  boardSearchUser = $state<string | undefined>(undefined);
  /** Earliest expanded year preserved on the current diary history entry. */
  diaryReach = $state<number | undefined>(undefined);
  /** Inline diary year restored on `popstate` (Back/Forward), never on initial load or reload. */
  diaryOpenYear = $state<string | undefined>(undefined);
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- callback list, not rendered
  readonly #fragmentListeners = new Set<(opened: { readonly token: string }) => void>();
  /** Signed-in account ID, stamped alongside workspace and board-search history state. */
  #activeUserId: string | undefined;
  /** Number of stacked card entries pushed in this card visit. */
  #cardDepth = 0;
  /**
   * Whether the entry beneath the card stack is the same board view without a card.
   * Board-origin closes step back directly onto that entry (preserving its `history.state`
   * such as `fvociBoardSearch` without an extra `replaceState`), whereas deep-link card
   * stacks replace the base card entry with the board view so Back leaves cleanly.
   */
  #cardFromBoard = false;
  /** Addresses that `go` has yet to write to the history, and the last of them. */
  #writes = 0;
  #heading: string | undefined;
  #currentEntryKey: string | undefined;
  #searchStampTimer: ReturnType<typeof setTimeout> | undefined;
  #searchStampPending: PendingSearchStamp | undefined;
  readonly #deferredSearch = new DeferredBoardSearch();

  constructor(basePath: string) {
    this.basePath = basePath;
    const initial = parseRoute(location.pathname, basePath, location.search);
    this.route = this.#captureTokens(initial, true);
    this.#applySnapshot(
      readRouteHistoryState(this.route, history.state, { restoreDiaryOpenYear: false }),
    );
    this.#currentEntryKey = stampInitialHistoryEntry(this.route);
  }

  /** Records the active signed-in user ID for history-state ownership checks. */
  setActiveUser(userId: string | undefined): void {
    this.#activeUserId = userId;
  }

  /** Subscribes to new `#token` arrivals on the active auth screen (`popstate` / `hashchange`). */
  onFragment(listener: (opened: { readonly token: string }) => void): () => void {
    this.#fragmentListeners.add(listener);
    return () => {
      this.#fragmentListeners.delete(listener);
    };
  }

  #takeRouteFragment(scope: string): void {
    const opened = { token: takeFragmentToken(scope) };
    this.fragment = opened;
    for (const listener of this.#fragmentListeners) listener(opened);
  }

  /**
   * Moves one-time URL tokens (`#token` on auth screens, `/invite/<token>`) out
   * of the address bar immediately when a route settles, before any lazy chunk
   * renders (`S10`), so components only read reactive state without `$derived` side effects.
   */
  #captureTokens(route: Route, initial = false): Route {
    if (route.kind === 'invite') {
      this.invitation = takeInviteToken(
        route.invitation,
        routePath({ kind: 'invite' }, this.basePath),
      );
      return { kind: 'invite' };
    }
    const scope = fragmentScopeOf(route);
    if (scope !== undefined && (initial || location.hash.length > 1)) {
      this.#takeRouteFragment(scope);
    }
    return route;
  }

  #snapshot(): RouteHistorySnapshot {
    return {
      workspaceId: this.historyWorkspaceId,
      workspaceUserId: this.historyWorkspaceUserId,
      cardDepth: this.#cardDepth,
      cardFromBoard: this.#cardFromBoard,
      boardSearch: this.boardSearch,
      boardSearchUser: this.boardSearchUser,
      diaryReach: this.diaryReach,
      diaryOpenYear: this.diaryOpenYear,
    };
  }

  #applySnapshot(snapshot: RouteHistorySnapshot): void {
    this.historyWorkspaceId = snapshot.workspaceId;
    this.historyWorkspaceUserId = snapshot.workspaceUserId;
    this.#cardDepth = snapshot.cardDepth;
    this.#cardFromBoard = snapshot.cardFromBoard;
    this.boardSearch = snapshot.boardSearch;
    this.boardSearchUser = snapshot.boardSearchUser;
    this.diaryReach = snapshot.diaryReach;
    this.diaryOpenYear = snapshot.diaryOpenYear;
  }

  #patchCurrentState(patch: Record<string, unknown>, expectedPath?: string): void {
    const targetPath =
      expectedPath ?? (this.#writes > 0 ? this.#heading : `${location.pathname}${location.search}`);
    afterOwnSteps(() => {
      if (targetPath !== undefined && `${location.pathname}${location.search}` !== targetPath) {
        return;
      }
      safePatchCurrentHistoryState(patch);
    });
  }

  #cancelBoardSearchStamp(): void {
    clearTimeout(this.#searchStampTimer);
    this.#searchStampTimer = undefined;
    this.#searchStampPending = undefined;
  }

  /** Immediately writes any pending coalesced board search query onto the current history entry. */
  flushBoardSearch(immediate = false): void {
    clearTimeout(this.#searchStampTimer);
    this.#searchStampTimer = undefined;
    const pending = this.#searchStampPending;
    this.#searchStampPending = undefined;
    if (!pending) return;
    this.#deferredSearch.delete(pending.entryKey);
    const patch = boardSearchPatch(pending.search, pending.userId);
    if (immediate) {
      if (`${location.pathname}${location.search}` === pending.path) {
        safePatchCurrentHistoryState(patch);
      }
      return;
    }
    this.#patchCurrentState(patch, pending.path);
  }

  /** Stamps the active workspace onto the current `/today` or `/me/time` history entry without pushing. */
  rememberHistoryWorkspace(workspaceId: string, userId?: string): void {
    if (this.route.kind !== 'todayHub' && this.route.kind !== 'meTime') return;
    if (
      this.#writes === 0 &&
      this.historyWorkspaceId === workspaceId &&
      this.historyWorkspaceUserId === userId &&
      readStringField(history.state, WORKSPACE_STATE) === workspaceId &&
      readStringField(history.state, WORKSPACE_USER_STATE) === userId
    ) {
      return;
    }
    this.historyWorkspaceId = workspaceId;
    this.historyWorkspaceUserId = userId;
    this.#patchCurrentState({
      [WORKSPACE_STATE]: workspaceId,
      [WORKSPACE_USER_STATE]: userId,
    });
  }

  /** Updates the board view search query and coalesces its `history.replaceState` stamp. */
  setBoardSearch(search: string, userId?: string): void {
    if (this.route.kind !== 'board' && this.route.kind !== 'shared') return;
    const owner = isSharedRoute(this.route) ? undefined : (userId ?? this.#activeUserId);
    const nextUser = search ? owner : undefined;
    if (this.boardSearch === search && this.boardSearchUser === nextUser) return;
    this.boardSearch = search;
    this.boardSearchUser = nextUser;
    const path =
      (this.#writes > 0 ? this.#heading : undefined) ?? `${location.pathname}${location.search}`;
    const entryKey = this.#currentEntryKey ?? `path:${path}`;
    this.#searchStampPending = { entryKey, path, search, userId: nextUser };
    clearTimeout(this.#searchStampTimer);
    this.#searchStampTimer = setTimeout(() => {
      this.flushBoardSearch();
    }, SEARCH_STAMP_DELAY);
  }

  /** Records the earliest expanded year on the current diary history entry without pushing. */
  setDiaryReach(year: number | undefined): void {
    if (this.route.kind !== 'diary') return;
    const next = normalizeDiaryReach(year);
    if (this.diaryReach === next) return;
    this.diaryReach = next;
    this.#patchCurrentState({ [DIARY_REACH_STATE]: next });
  }

  /** Records an inline opened diary year on `history.state` (restored on `popstate` only). */
  setDiaryOpenYear(year: string | undefined): void {
    if (this.route.kind !== 'diary') return;
    const next = normalizeDiaryYear(year);
    if (
      this.#writes === 0 &&
      this.diaryOpenYear === next &&
      readYearField(history.state, DIARY_OPEN_YEAR_STATE) === next
    ) {
      return;
    }
    this.diaryOpenYear = next;
    this.#patchCurrentState({ [DIARY_OPEN_YEAR_STATE]: next });
  }

  /** Starts following the back, forward, pagehide, and same-document fragment navigations. */
  listen(): () => void {
    const onPopState = (): void => {
      if (this.#writes > 0) return;
      if (this.#searchStampPending) this.#deferredSearch.save(this.#searchStampPending);
      this.#cancelBoardSearchStamp();
      const parsed = parseRoute(location.pathname, this.basePath, location.search);
      const next = this.#captureTokens(parsed);
      const landedKey = readStringField(history.state, ENTRY_KEY_STATE);
      this.#currentEntryKey = landedKey;
      const snapshot = readRouteHistoryState(next, history.state, { restoreDiaryOpenYear: true });
      this.#deferredSearch.restoreFor(
        next,
        landedKey,
        `${location.pathname}${location.search}`,
        snapshot,
      );
      this.#applySnapshot(snapshot);
      if (sameRoute(next, this.route)) return;
      this.route = next;
    };
    const onHashChange = (): void => {
      const scope = fragmentScopeOf(this.route);
      if (scope !== undefined && location.hash.length > 1) {
        this.#takeRouteFragment(scope);
      }
    };
    const onPageHide = (): void => {
      this.flushBoardSearch();
    };
    const offBeforeOverlayPush = onBeforeOverlayPush(() => {
      this.flushBoardSearch(true);
    });
    window.addEventListener('popstate', onPopState);
    window.addEventListener('hashchange', onHashChange);
    window.addEventListener('pagehide', onPageHide);
    return () => {
      this.#cancelBoardSearchStamp();
      offBeforeOverlayPush();
      window.removeEventListener('popstate', onPopState);
      window.removeEventListener('hashchange', onHashChange);
      window.removeEventListener('pagehide', onPageHide);
    };
  }

  href(route: RouteTarget): string {
    return routePath(route, this.basePath);
  }

  /** The address of the page of an invitation, by its token. */
  inviteHref(token: string): string {
    return buildUrl(`/invite/${encodeURIComponent(token)}`, this.basePath);
  }

  /** Loads the page anew at a route (signing out, another account signing in). */
  restart(route: RouteTarget, options: { replace?: boolean; query?: string } = {}): void {
    this.#cancelBoardSearchStamp();
    this.#deferredSearch.clear();
    const released = releaseOverlayEntries();
    const address = this.href(route) + (options.query ? `?${options.query}` : '');
    if (released > 1) {
      stepBack(released - 1);
      afterOwnSteps(() => {
        window.location.replace(address);
      });
      return;
    }
    if (released > 0 || options.replace) window.location.replace(address);
    else window.location.assign(address);
  }

  /** Goes to a route. `replace` puts it in place of the current entry instead of after it. */
  go(route: RouteTarget, options: RouteTransitionOptions = {}): void {
    this.flushBoardSearch();
    const previous = this.route;
    const next = this.#captureTokens(settled(route));
    const path = routePath(next, this.basePath);
    if (isSharedRoute(next) !== isSharedRoute(previous)) {
      window.location.assign(path);
      return;
    }
    const before = this.#snapshot();
    this.#applySnapshot(
      transitionRouteHistoryState(previous, next, before, this.#activeUserId, options),
    );
    const shown = this.#writes > 0 ? this.#heading : `${location.pathname}${location.search}`;
    if (path !== shown) {
      const replace = options.replace === true;
      const entryKey = replace ? (this.#currentEntryKey ?? nextEntryKey()) : nextEntryKey();
      this.#currentEntryKey = entryKey;
      const nextState = buildRouteHistoryState(next, this.#snapshot(), entryKey);
      this.#writes += 1;
      this.#heading = path;
      afterOwnSteps(() => {
        const released = releaseOverlayEntries();
        const stepsToDrop = replace ? released : released - 1;
        if (stepsToDrop > 0) {
          stepBackThen(stepsToDrop, () => {
            this.#writes -= 1;
            history.replaceState(nextState, '', path);
          });
          return;
        }
        this.#writes -= 1;
        if (replace || released > 0) history.replaceState(nextState, '', path);
        else history.pushState(nextState, '', path);
      });
    } else {
      const diaryPatch = samePathDiaryPatch(next, before, this.#snapshot(), options);
      if (diaryPatch) this.#patchCurrentState(diaryPatch);
    }
    this.route = next;
  }

  openContainer(container: ContainerPlace): void {
    this.go(placeRoute(container));
  }

  openPage(pageId: string | undefined, options: { replace?: boolean } = {}): void {
    if (this.route.kind !== 'wiki') return;
    this.go({ workspaceId: this.route.workspaceId, wikiId: this.route.wikiId, pageId }, options);
  }

  openDay(
    monthDay: string,
    options: { year?: string; reach?: number; replace?: boolean } = {},
  ): void {
    if (this.route.kind !== 'diary') return;
    this.go(
      {
        workspaceId: this.route.workspaceId,
        diaryId: this.route.diaryId,
        monthDay,
        ...(options.year ? { year: options.year } : {}),
      },
      {
        ...(options.replace !== undefined ? { replace: options.replace } : {}),
        ...(options.reach !== undefined ? { diaryReach: options.reach } : {}),
      },
    );
  }

  openUnit(unitId: string | undefined, options: { replace?: boolean } = {}): void {
    if (this.route.kind !== 'course') return;
    this.go(
      { workspaceId: this.route.workspaceId, courseId: this.route.courseId, unitId },
      options,
    );
  }

  /** Switches the active tab of the course shown (`units` clears `?tab=`). */
  openCourseTab(tab: CourseTab, options: { meetingId?: string; replace?: boolean } = {}): void {
    if (this.route.kind !== 'course') return;
    this.go(
      {
        workspaceId: this.route.workspaceId,
        courseId: this.route.courseId,
        unitId: this.route.unitId,
        ...(tab === 'units' ? {} : { courseTab: tab }),
        ...(tab === 'meetings' && options.meetingId ? { meetingId: options.meetingId } : {}),
      },
      options,
    );
  }

  openView(viewId: string): void {
    if (this.route.kind === 'shared') {
      this.go({ boardId: this.route.boardId, viewId, readToken: this.route.readToken });
    } else if (this.route.kind === 'board') {
      this.go({ workspaceId: this.route.workspaceId, boardId: this.route.boardId, viewId });
    }
  }

  openCard(cardId: string, options: { replace?: boolean } = {}): void {
    if (this.route.kind !== 'board' && this.route.kind !== 'shared') return;
    if (this.route.viewId === undefined || this.route.cardId === cardId) return;
    const hadCard = this.route.cardId !== undefined;
    const replace = options.replace === true;
    const fromBoard = hadCard ? this.#cardFromBoard : !replace;
    const depth = replace ? this.#cardDepth : hadCard ? this.#cardDepth + 1 : 1;
    this.go({ ...this.route, cardId }, { replace, cardStack: { depth, fromBoard } });
  }

  closeCard(): void {
    if (this.route.kind !== 'board' && this.route.kind !== 'shared') return;
    if (this.route.cardId === undefined) return;
    this.flushBoardSearch();
    const withoutCard = settled({ ...this.route, cardId: undefined });
    const [depth, fromBoard] = [this.#cardDepth, this.#cardFromBoard];
    this.#cardDepth = 0;
    this.#cardFromBoard = false;
    if (depth <= 0) {
      this.go(withoutCard, { replace: true });
      return;
    }
    const path = routePath(withoutCard, this.basePath);
    const entryKey = this.#currentEntryKey ?? nextEntryKey();
    if (!fromBoard) this.#currentEntryKey = entryKey;
    const nextState = fromBoard
      ? null
      : buildRouteHistoryState(withoutCard, this.#snapshot(), entryKey);
    this.route = withoutCard;
    this.#writes += 1;
    this.#heading = path;
    afterOwnSteps(() => {
      const steps = depth + Math.max(releaseOverlayEntries(), overlayDepth(history.state));
      if (fromBoard) {
        this.#writes -= 1;
        stepBack(steps);
      } else {
        stepBackThen(steps, () => {
          this.#writes -= 1;
          history.replaceState(nextState, '', path);
        });
      }
    });
  }
}
