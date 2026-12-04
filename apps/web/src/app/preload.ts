/**
 * Fetches ahead the code of a page the reader is about to open (`warmPage`):
 * a board, a wiki, a course, a trip or a diary, Today or the graph, as the
 * pointer comes over its link in the sidebar or the search, or the focus
 * comes to it. The pane's own `LazyChunk`s then find the module already
 * loaded (the browser keeps each module once). The search's own dialog is
 * warmed by its buttons (`searchDialogBodyChunk`).
 *
 * Each is fetched once: a second warming is nothing, while the first is on its
 * way or after it came. One that failed is forgotten, and the next warming
 * asks again; opening the page asks for itself in any case (`LazyChunk.ensure`).
 * Nothing here is imported before sign-in: the workspace shell imports it.
 */
import type { ContainerKind } from '$lib/logic/wire.ts';

export type WarmedPage = ContainerKind | 'today' | 'graph';

const LOADS: Record<WarmedPage, () => Promise<unknown>> = {
  board: () => import('./BoardPage.svelte'),
  wiki: () => import('./WikiPage.svelte'),
  course: () => import('./CoursePage.svelte'),
  trip: () => import('./TripPage.svelte'),
  diary: () => import('./DiaryPage.svelte'),
  today: () => import('./TodayHubPage.svelte'),
  graph: () => import('./GraphPage.svelte'),
};

/**
 * A warming of each of `loads`, at most one on its way or done at a time;
 * one that failed is forgotten.
 */
export function warmer<K extends string>(
  loads: Record<K, () => Promise<unknown>>,
): (what: K) => void {
  const warming = new Map<K, Promise<unknown>>();
  return (what) => {
    if (warming.has(what)) return;
    const going = loads[what]().catch(() => {
      if (warming.get(what) === going) warming.delete(what);
    });
    warming.set(what, going);
  };
}

/** Fetches ahead the page of a kind of container, of Today or of the graph. */
export const warmPage: (page: WarmedPage) => void = warmer(LOADS);
