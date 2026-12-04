/** The one list of the search: its places in their sections, then its hits, and the row chosen. */
import { describe, expect, it } from 'vitest';

import {
  activeRow,
  placeSections,
  rowKey,
  searchRows,
  type SearchPlace,
} from '$lib/features/search/search-rows.ts';
import type { SearchHit } from '$lib/state/content-search.ts';

const place = (id: string, section: SearchPlace['section']): SearchPlace => ({
  id,
  section,
  title: id,
  mark: { kind: 'container', icon: '', containerKind: 'board' },
  href: `#${id}`,
  go: () => undefined,
});

const hit = (id: string): SearchHit => ({
  id,
  kind: 'card',
  containerId: 'board',
  containerKind: 'board',
  title: id,
  snippet: [],
});

describe('the rows of the search', () => {
  it('lists the places section by section, whatever order they came in, then the hits', () => {
    const places = [place('far', 'more'), place('plan', 'jumps'), place('star', 'favorites')];
    const rows = searchRows(places, [hit('card')]);
    expect(rows.map(rowKey)).toEqual(['favorites:star', 'jumps:plan', 'more:far', 'hit:card:card']);
    expect(placeSections(places).map(({ section, start }) => [section, start])).toEqual([
      ['favorites', 0],
      ['jumps', 1],
      ['more', 2],
    ]);
  });

  it('keys a place by its section, so one in two sections is two rows', () => {
    const rows = searchRows([place('plan', 'recent'), place('plan', 'jumps')], []);
    expect(new Set(rows.map(rowKey)).size).toBe(2);
  });

  it('chooses what the reader chose while it is listed', () => {
    const rows = searchRows([place('plan', 'jumps')], [hit('a'), hit('b')]);
    expect(activeRow(rows, 'hit:card:b')).toBe(2);
    expect(activeRow(rows, 'hit:card:gone')).toBe(0);
  });

  it('else the first place known from the words, else the first hit, never a board found late', () => {
    expect(activeRow(searchRows([place('far', 'more')], [hit('a')]), undefined)).toBe(1);
    expect(
      activeRow(searchRows([place('far', 'more'), place('plan', 'jumps')], [hit('a')]), undefined),
    ).toBe(0);
    expect(activeRow(searchRows([place('far', 'more')], []), undefined)).toBe(0);
    expect(activeRow([], undefined)).toBe(0);
  });
});
