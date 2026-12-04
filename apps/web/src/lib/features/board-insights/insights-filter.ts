/**
 * The conditions of a view's filter that the insights give a part of the
 * cards, and the view's filter narrowed by them. A part is given one only
 * where it says exactly that part: a view narrowed by it then shows the
 * cards the part listed, no more and no fewer (`isClauseMet` of
 * `$lib/logic/filter.ts` is what reads it), where the view shows them all
 * already. The narrowed filter nests no deeper than the server keeps a
 * view's filter.
 */
import {
  cardProperty,
  isFilterGroup,
  plainPropertyValue,
  type Card,
  type FilterClause,
  type FilterGroup,
  type PropertyTemplate,
} from '$lib/logic/wire.ts';

/** A condition on one property. */
export const clause = (
  propertyId: string,
  condition: FilterClause['condition'],
  values: string[],
): FilterClause => ({ propertyId, condition, values });

/**
 * Whether a filter takes the card's value of a property for empty
 * (`isEmpty`, `isNotSet`): an empty text or list, or no value at all.
 */
export function emptyToFilters(card: Card, property: PropertyTemplate): boolean {
  const plain = plainPropertyValue(cardProperty(card, property.id));
  return !(typeof plain === 'string' || Array.isArray(plain)) || plain.length === 0;
}

/**
 * Whether the view, showing `shown` now, shows every card listed. Narrowed by
 * a part's filter, the view keeps its own filter and the reader's quick
 * filters and search: it then shows just the listed cards only where each of
 * them passes those already. Of the view's cards it always does; of the
 * board's, a card the view's filter, a quick filter ("Not done") or the
 * search leaves out would be listed and never shown.
 */
export function showsEvery(cardIds: readonly string[], shown: readonly Card[]): boolean {
  const ids = new Set(shown.map((card) => card.id));
  return cardIds.every((id) => ids.has(id));
}

/**
 * How deep groups may nest in a view's filter, the outermost at 0: the
 * server refuses a view whose filter goes deeper (`MAX_FILTER_DEPTH` of
 * `crates/model/src/view_fields.rs`).
 */
export const MAX_FILTER_DEPTH = 8;

/** How deep the groups of `group` nest: 0 for a group of conditions alone. */
function nesting(group: FilterGroup): number {
  let deepest = 0;
  for (const part of group.filters) {
    if (isFilterGroup(part)) deepest = Math.max(deepest, nesting(part) + 1);
  }
  return deepest;
}

/**
 * The filter of a view narrowed by `clauses` as well: added to its conditions
 * where they must all hold, else held beside the whole of it, one group
 * deeper. Undefined where that would nest deeper than the server keeps.
 */
export function narrowedFilter(
  filter: FilterGroup,
  clauses: readonly FilterClause[],
): FilterGroup | undefined {
  if (filter.operation === 'and') return { ...filter, filters: [...filter.filters, ...clauses] };
  if (filter.filters.length === 0) return { operation: 'and', filters: [...clauses] };
  if (nesting(filter) + 1 > MAX_FILTER_DEPTH) return undefined;
  return { operation: 'and', filters: [filter, ...clauses] };
}
