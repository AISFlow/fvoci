import { describe, expect, it } from 'vitest';

import {
  bandFor,
  tableLayout,
  WINDOW_FROM,
  type TablePiece,
  type WindowInput,
  type WindowList,
} from '$lib/features/views/table/table-window.ts';

const ROW = 37;
const ids = (prefix: string, count: number): string[] =>
  Array.from({ length: count }, (_, at) => `${prefix}${String(at)}`);

/** 250 rows: three groups, the middle one folded, each with a row that adds a card. */
const GROUPS: WindowList[] = [
  { id: 'a', header: true, rows: ids('a', 120), add: true },
  { id: 'b', header: true, rows: [], add: false },
  { id: 'c', header: true, rows: ids('c', 130), add: true },
];

function input(overrides: Partial<WindowInput> = {}): WindowInput {
  return {
    lists: GROUPS,
    looseAdd: false,
    windowed: true,
    height: (key) => (key.startsWith('c1') ? 60 : ROW),
    top: ROW,
    from: 0,
    to: 800,
    pins: [],
    dragged: [],
    ...overrides,
  };
}

const drawn = (pieces: readonly TablePiece[]): number[] =>
  pieces.flatMap((piece) => (piece.kind === 'row' ? [piece.index] : []));

/** How high a group's rows and blanks stand, together. */
const heightOf = (pieces: readonly TablePiece[], list: WindowList, at: WindowInput): number =>
  pieces.reduce(
    (total, piece) =>
      total + (piece.kind === 'blank' ? piece.height : at.height(list.rows[piece.index] ?? '')),
    0,
  );

describe('the window of a long table', () => {
  it('is drawn whole up to WINDOW_FROM rows, with no blanks', () => {
    const layout = tableLayout(input({ windowed: false }));
    expect(layout.lists.map((list) => list.pieces.length)).toEqual([120, 0, 130]);
    expect(WINDOW_FROM).toBe(80);
  });

  it('draws the rows in sight, and a blank as high as the rows for every run of the others', () => {
    for (const scrollTop of [0, 1000, 4321, 6000, 9000, 20_000]) {
      const at = input(bandFor(undefined, scrollTop, 800));
      const layout = tableLayout(at);
      for (const [index, list] of GROUPS.entries()) {
        const pieces = layout.lists[index]?.pieces ?? [];
        const full = list.rows.reduce((total, cardId) => total + at.height(cardId), 0);
        expect(heightOf(pieces, list, at), `group ${list.id} at ${String(scrollTop)}`).toBe(full);
        // Both ends are always there, empty or not.
        expect(pieces[0]).toMatchObject({ kind: 'blank', key: 'start' });
        expect(pieces.at(-1)).toMatchObject({ kind: 'blank', key: 'end' });
      }
    }
  });

  it('draws only those near what is in sight', () => {
    const layout = tableLayout(input({ from: 2000, to: 2400 }));
    // The first group's rows start one heading and one row of headings down: 74 pixels.
    expect(drawn(layout.lists[0]?.pieces ?? [])).toEqual(ids('', 11).map((_, at) => 52 + at));
    expect(drawn(layout.lists[2]?.pieces ?? [])).toEqual([]);
  });

  it('draws the rows near each pin wherever they are, and runs that meet as one', () => {
    const pins = ['a100', 'c5', 'c8', undefined, 'gone'];
    const layout = tableLayout(input({ pins }));
    const first = drawn(layout.lists[0]?.pieces ?? []);
    expect(first.slice(-7)).toEqual([97, 98, 99, 100, 101, 102, 103]);
    expect(drawn(layout.lists[2]?.pieces ?? [])).toEqual([2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    const blanks = (layout.lists[2]?.pieces ?? []).filter((piece) => piece.kind === 'blank');
    expect(blanks.map((piece) => piece.key)).toEqual(['start', 'end']);
  });

  it('counts a row for a drag among those of its group that are not dragged', () => {
    const layout = tableLayout(input({ dragged: ['a1', 'a110'] }));
    const rows = (layout.lists[0]?.pieces ?? []).filter((piece) => piece.kind === 'row');
    const byIndex = new Map(rows.map((piece) => [piece.index, piece.at]));
    expect(byIndex.get(0)).toBe(0);
    expect(byIndex.get(1)).toBe(-1);
    expect(byIndex.get(2)).toBe(1);
    // Far down, and drawn because it is dragged.
    expect(byIndex.get(110)).toBe(-1);
    expect(byIndex.get(111)).toBe(109);
  });

  it('tells where every row stands among all of them, drawn or not', () => {
    const layout = tableLayout(input({ looseAdd: true, pins: ['c129'] }));
    // 1 the headings; group a: heading 2, rows 3 to 122, adding row 123; group b: heading 124;
    // group c: heading 125, rows 126 to 255, adding row 256; the loose adding row; the totals.
    expect(layout.lists.map((list) => [list.headerIndex, list.addIndex])).toEqual([
      [2, 123],
      [124, 0],
      [125, 256],
    ]);
    const last = (layout.lists[2]?.pieces ?? []).filter((piece) => piece.kind === 'row').at(-1);
    expect(last).toMatchObject({ index: 129, rowIndex: 255 });
    expect(layout.looseAddIndex).toBe(257);
    expect(layout.totalsIndex).toBe(258);
    expect(layout.rowCount).toBe(258);
  });
});

describe('the band drawn', () => {
  it('stays while what is in sight is half a screen inside it, and moves past that', () => {
    const band = bandFor(undefined, 1000, 800);
    expect(band).toEqual({ from: 200, to: 2600 });
    expect(bandFor(band, 1399, 800)).toBe(band);
    expect(bandFor(band, 601, 800)).toBe(band);
    expect(bandFor(band, 1401, 800)).toEqual({ from: 601, to: 3001 });
    expect(bandFor(band, 599, 800)).toEqual({ from: -201, to: 2199 });
  });

  it('takes a screen to be 800 pixels where nothing is laid out', () => {
    expect(bandFor(undefined, 0, 0)).toEqual({ from: -800, to: 1600 });
  });
});
