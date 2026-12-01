/**
 * Pure `history.state` field keys, readers, builders, route-transition context
 * rules, and rate-limit-safe state patching helpers used by `Router`.
 */
import { cardIdOf, shownContainerId, workspaceIdOf, type Route } from './route-path.ts';

/** Trailing delay before stamping board search into `history.state`, avoiding WebKit rate limits. */
export const SEARCH_STAMP_DELAY = 350;

export interface PendingSearchStamp {
  readonly path: string;
  readonly search: string;
  readonly userId: string | undefined;
}

export const WORKSPACE_STATE = 'fvociWorkspaceId';
export const WORKSPACE_USER_STATE = 'fvociWorkspaceUserId';
export const CARD_DEPTH_STATE = 'fvociCardDepth';
export const CARD_FROM_BOARD_STATE = 'fvociCardFromBoard';
export const BOARD_SEARCH_STATE = 'fvociBoardSearch';
export const BOARD_SEARCH_USER_STATE = 'fvociBoardSearchUser';
export const DIARY_REACH_STATE = 'fvociDiaryReach';
export const DIARY_OPEN_YEAR_STATE = 'fvociDiaryOpenYear';

export interface RouteHistorySnapshot {
  workspaceId: string | undefined;
  workspaceUserId: string | undefined;
  cardDepth: number;
  cardFromBoard: boolean;
  boardSearch: string;
  boardSearchUser: string | undefined;
  diaryReach: number | undefined;
  diaryOpenYear: string | undefined;
}

export interface RouteTransitionOptions {
  replace?: boolean;
  cardStack?: { readonly depth: number; readonly fromBoard: boolean };
  diaryReach?: number;
}

export function fragmentScopeOf(route: Route): string | undefined {
  if (route.kind === 'passwordReset') return 'reset-password';
  if (route.kind === 'emailVerify') return 'verify-email';
  if (route.kind === 'emailConfirm') return 'confirm-email';
  if (route.kind === 'emailRevert') return 'revert-email';
  return undefined;
}

function sameBoardView(a: Route, b: Route): boolean {
  if (a.kind === 'board' && b.kind === 'board') {
    return a.workspaceId === b.workspaceId && a.boardId === b.boardId && a.viewId === b.viewId;
  }
  return (
    a.kind === 'shared' &&
    b.kind === 'shared' &&
    a.boardId === b.boardId &&
    a.readToken === b.readToken &&
    a.viewId === b.viewId
  );
}

const sameDiaryDay = (a: Route, b: Route): boolean =>
  a.kind === 'diary' &&
  b.kind === 'diary' &&
  a.workspaceId === b.workspaceId &&
  a.diaryId === b.diaryId &&
  a.monthDay === b.monthDay;

export const stateObject = (state: unknown): Record<string, unknown> | undefined =>
  typeof state === 'object' && state !== null ? (state as Record<string, unknown>) : undefined;

export const readStringField = (state: unknown, key: string): string | undefined => {
  const value = stateObject(state)?.[key];
  return typeof value === 'string' && value !== '' ? value : undefined;
};

export const readIntField = (state: unknown, key: string, min: number): number | undefined => {
  const value = stateObject(state)?.[key];
  return typeof value === 'number' && Number.isInteger(value) && value >= min ? value : undefined;
};

export const readYearField = (state: unknown, key: string): string | undefined =>
  normalizeDiaryYear(readStringField(state, key));

export const normalizeDiaryYear = (year: string | undefined): string | undefined =>
  year && /^[1-9]\d{3}$/u.test(year) ? year : undefined;

export const normalizeDiaryReach = (year: number | undefined): number | undefined =>
  year !== undefined && Number.isInteger(year) && year > 0 ? year : undefined;

export function readRouteHistoryState(
  route: Route,
  state: unknown,
  options: { restoreDiaryOpenYear?: boolean } = {},
): RouteHistorySnapshot {
  const nonSpace = route.kind === 'todayHub' || route.kind === 'meTime';
  const onCard = cardIdOf(route) !== undefined;
  const onBoard = route.kind === 'board' || route.kind === 'shared';
  const boardSearch = onBoard ? (readStringField(state, BOARD_SEARCH_STATE) ?? '') : '';
  return {
    workspaceId: nonSpace ? readStringField(state, WORKSPACE_STATE) : undefined,
    workspaceUserId: nonSpace ? readStringField(state, WORKSPACE_USER_STATE) : undefined,
    cardDepth: onCard ? (readIntField(state, CARD_DEPTH_STATE, 0) ?? 0) : 0,
    cardFromBoard: onCard && stateObject(state)?.[CARD_FROM_BOARD_STATE] === true,
    boardSearch,
    boardSearchUser:
      onBoard && boardSearch !== '' ? readStringField(state, BOARD_SEARCH_USER_STATE) : undefined,
    diaryReach: route.kind === 'diary' ? readIntField(state, DIARY_REACH_STATE, 1) : undefined,
    diaryOpenYear:
      route.kind === 'diary' && options.restoreDiaryOpenYear
        ? readYearField(state, DIARY_OPEN_YEAR_STATE)
        : undefined,
  };
}

export function transitionRouteHistoryState(
  previous: Route,
  next: Route,
  current: RouteHistorySnapshot,
  activeUserId: string | undefined,
  options: RouteTransitionOptions,
): RouteHistorySnapshot {
  const nonSpace = next.kind === 'todayHub' || next.kind === 'meTime';
  const workspaceId = nonSpace ? (workspaceIdOf(previous) ?? current.workspaceId) : undefined;
  const workspaceUserId = workspaceId ? (activeUserId ?? current.workspaceUserId) : undefined;

  const keepSearch = sameBoardView(next, previous);
  const boardSearch = keepSearch ? current.boardSearch : '';
  const boardSearchUser = keepSearch ? current.boardSearchUser : undefined;

  const keepDiaryDay = options.replace === true && sameDiaryDay(next, previous);
  const diaryReach =
    next.kind === 'diary' && options.diaryReach !== undefined
      ? Number.isInteger(options.diaryReach) && options.diaryReach > 0
        ? options.diaryReach
        : undefined
      : keepDiaryDay
        ? current.diaryReach
        : undefined;
  const diaryOpenYear = keepDiaryDay ? current.diaryOpenYear : undefined;

  let cardDepth = 0;
  let cardFromBoard = false;
  if (cardIdOf(next) !== undefined) {
    if (options.cardStack) {
      ({ depth: cardDepth, fromBoard: cardFromBoard } = options.cardStack);
    } else if (
      options.replace === true &&
      cardIdOf(previous) !== undefined &&
      shownContainerId(next) === shownContainerId(previous)
    ) {
      ({ cardDepth, cardFromBoard } = current);
    }
  }

  return {
    workspaceId,
    workspaceUserId,
    cardDepth,
    cardFromBoard,
    boardSearch,
    boardSearchUser,
    diaryReach,
    diaryOpenYear,
  };
}

export function buildRouteHistoryState(
  route: Route,
  snapshot: RouteHistorySnapshot,
): Record<string, unknown> | null {
  const state: Record<string, unknown> = {};
  if (route.kind === 'todayHub' || route.kind === 'meTime') {
    if (snapshot.workspaceId) state[WORKSPACE_STATE] = snapshot.workspaceId;
    if (snapshot.workspaceUserId) state[WORKSPACE_USER_STATE] = snapshot.workspaceUserId;
  }
  if (cardIdOf(route) !== undefined) {
    if (snapshot.cardDepth > 0) state[CARD_DEPTH_STATE] = snapshot.cardDepth;
    if (snapshot.cardFromBoard) state[CARD_FROM_BOARD_STATE] = true;
  }
  if ((route.kind === 'board' || route.kind === 'shared') && snapshot.boardSearch !== '') {
    state[BOARD_SEARCH_STATE] = snapshot.boardSearch;
    if (snapshot.boardSearchUser) state[BOARD_SEARCH_USER_STATE] = snapshot.boardSearchUser;
  }
  if (route.kind === 'diary') {
    if (snapshot.diaryReach !== undefined) state[DIARY_REACH_STATE] = snapshot.diaryReach;
    if (snapshot.diaryOpenYear !== undefined) {
      state[DIARY_OPEN_YEAR_STATE] = snapshot.diaryOpenYear;
    }
  }
  return Object.keys(state).length > 0 ? state : null;
}

/**
 * Replaces only `history.state` on the current entry, swallowing browser rate-limit
 * errors (e.g. WebKit `SecurityError` at 100 calls / 30 s) so state stamps never
 * throw out of input handlers or queued history drains.
 */
export function safePatchCurrentHistoryState(patch: Record<string, unknown>): void {
  const merged = { ...stateObject(history.state), ...patch };
  const next = Object.fromEntries(
    Object.entries(merged).filter(([, value]) => value !== undefined),
  );
  const cleaned = Object.keys(next).length > 0 ? next : null;
  try {
    history.replaceState(cleaned, '', `${location.pathname}${location.search}${location.hash}`);
  } catch {
    // State-only stamp: never throw out of input handlers or queued drains if throttled.
  }
}
