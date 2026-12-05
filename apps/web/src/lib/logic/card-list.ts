/** From the cards of a board to the cards a view shows, in its order. */
import { applyFilterGroup, type FilterContext } from './filter.ts';
import { searchFilterCards } from './search.ts';
import { sortCards, type SortContext } from './sort.ts';
import type { Card, PropertyTemplate, ViewQuery } from './wire.ts';

export type ViewCardContext = Pick<
  SortContext,
  'usernameOf' | 'locale' | 'timeZone' | 'cardTitle'
> &
  Pick<FilterContext, 'meId' | 'now' | 'today' | 'weekStart' | 'doneWhen'>;

/**
 * Stage 1: cards of a view filtered by `view.filter` and sorted by `view.sort`
 * or else in the board's manual order, independent of transient `searchText` (§1.2.4).
 */
export function filteredCardsOfView(
  cards: readonly Card[],
  templates: readonly PropertyTemplate[],
  view: ViewQuery,
  context: ViewCardContext,
): Card[] {
  let result = cards.filter((card) => !card.limited);
  result = applyFilterGroup(view.filter, templates, result, context);
  return sortCards(result, {
    ...context,
    templates,
    sort: view.sort,
  });
}

/** Stage 2: narrows already-filtered and sorted cards by `searchText` (§1.2.4). */
export function narrowCardsBySearch(
  filtered: readonly Card[],
  templates: readonly PropertyTemplate[],
  searchText: string,
): Card[] {
  return searchText ? searchFilterCards(filtered, templates, searchText) : [...filtered];
}
