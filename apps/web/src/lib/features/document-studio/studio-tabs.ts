/**
 * The documents open in the studio, as tabs: kept for the browser tab
 * (`sessionStorage`), by reader and workspace, so that a page loaded again
 * opens the same ones and another workspace's are never shown here.
 *
 * Only identifiers are kept (container and file), never a name or a line of
 * a document: the names are read from the server when the tabs are shown,
 * as the reader may read them then. The studio keeps no tab of a diary or of
 * the reader's own space (studio-drafts.ts `keeps`); signing out, or a
 * session that ends, forgets the tabs (`STUDIO_KEYS`, `forgetUnscoped`).
 */
import { STUDIO_KEYS } from '$lib/file-viewer/studio.ts';

const PREFIX = `${STUDIO_KEYS}tabs:`;

/** The most tabs open: opening one more closes the one opened longest ago. */
export const TAB_LIMIT = 12;

export interface StudioTab {
  readonly containerId: string;
  readonly fileId: string;
}

export interface TabsPlace {
  readonly userId: string;
  readonly workspaceId: string;
}

/** An identifier as the server writes one: no separator of a path, not too long. */
const ID = /^[\w.-]{1,200}$/;

export const sameTab = (a: StudioTab, b: StudioTab): boolean =>
  a.containerId === b.containerId && a.fileId === b.fileId;

function isTab(value: unknown): value is StudioTab {
  if (typeof value !== 'object' || value === null) return false;
  const { containerId, fileId } = value as Record<string, unknown>;
  return (
    typeof containerId === 'string' &&
    ID.test(containerId) &&
    typeof fileId === 'string' &&
    ID.test(fileId)
  );
}

/**
 * The tabs with `tab` open: at the end, unless it is open already; the oldest
 * go past the limit. A tab `pinned` (changes that would be lost: no draft is
 * kept of it) does not go, the next oldest does; past the limit by as many as
 * are pinned when no other can.
 */
export function withTab(
  tabs: readonly StudioTab[],
  tab: StudioTab,
  pinned: (tab: StudioTab) => boolean = () => false,
): StudioTab[] {
  if (tabs.some((each) => sameTab(each, tab))) return [...tabs];
  const next = [...tabs, { containerId: tab.containerId, fileId: tab.fileId }];
  while (next.length > TAB_LIMIT) {
    const oldest = next.findIndex((each, at) => at < next.length - 1 && !pinned(each));
    if (oldest < 0) break;
    next.splice(oldest, 1);
  }
  return next;
}

/**
 * The tabs without `tab`, and the one to show in its place where it was the
 * one shown: the tab after it, or else the one before; none when it was the last.
 */
export function withoutTab(
  tabs: readonly StudioTab[],
  tab: StudioTab,
): { tabs: StudioTab[]; next: StudioTab | undefined } {
  const at = tabs.findIndex((each) => sameTab(each, tab));
  if (at < 0) return { tabs: [...tabs], next: undefined };
  const rest = tabs.filter((_, index) => index !== at);
  return { tabs: rest, next: rest[at] ?? rest[at - 1] };
}

const keyOf = ({ userId, workspaceId }: TabsPlace): string => `${PREFIX}${userId}:${workspaceId}`;

/** The tabs kept for the reader in the workspace; none where nothing is kept. */
export function readTabs(place: TabsPlace): StudioTab[] {
  try {
    const kept: unknown = JSON.parse(sessionStorage.getItem(keyOf(place)) ?? '[]');
    return Array.isArray(kept) ? kept.filter(isTab).slice(0, TAB_LIMIT) : [];
  } catch {
    return [];
  }
}

/** Keeps the tabs for the reader in the workspace; none forgets them. */
export function keepTabs(place: TabsPlace, tabs: readonly StudioTab[]): void {
  try {
    if (tabs.length === 0) sessionStorage.removeItem(keyOf(place));
    else
      sessionStorage.setItem(keyOf(place), JSON.stringify(tabs.slice(0, TAB_LIMIT).filter(isTab)));
  } catch {
    // Without storage the tabs last as long as the page.
  }
}
