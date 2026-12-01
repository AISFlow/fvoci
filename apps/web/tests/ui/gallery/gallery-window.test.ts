import { describe, expect, it } from 'vitest';

import {
  galleryPieces,
  gridOf,
  WINDOW_FROM,
  type GalleryInput,
  type GalleryPiece,
} from '$lib/features/views/gallery/gallery-window.ts';

const GAP = 12;

/** 241 items (240 cards and the tile that adds one) in rows of four, every tenth row higher. */
function input(overrides: Partial<GalleryInput> = {}): GalleryInput {
  return {
    count: 241,
    columns: 4,
    gap: GAP,
    top: 12,
    windowed: true,
    rowHeight: (row) => (row % 10 === 0 ? 320 : 280),
    from: 0,
    to: 900,
    pins: [],
    ...overrides,
  };
}

const items = (pieces: readonly GalleryPiece[]): number[] =>
  pieces.flatMap((piece) => (piece.kind === 'item' ? [piece.index] : []));

/** How high the grid's content stands: rows, blanks, and the gap after each but the last. */
function heightOf(pieces: readonly GalleryPiece[], at: GalleryInput): number {
  const rows: number[] = [];
  let row = -1;
  for (const piece of pieces) {
    if (piece.kind === 'blank') {
      if (piece.rows > 0) rows.push(piece.height);
      row = -1;
      continue;
    }
    const of = Math.floor(piece.index / at.columns);
    if (of !== row) rows.push(at.rowHeight(of));
    row = of;
  }
  return rows.reduce((total, height) => total + height, 0) + at.gap * (rows.length - 1);
}

describe('the window of a long gallery', () => {
  it('is drawn whole up to WINDOW_FROM cards, with no blanks', () => {
    expect(WINDOW_FROM).toBe(80);
    expect(items(galleryPieces(input({ windowed: false })))).toEqual(
      Array.from({ length: 241 }, (_, index) => index),
    );
  });

  it('draws whole rows near what is in sight, and stands as high as the grid drawn whole', () => {
    const rows = Math.ceil(241 / 4);
    const whole = Array.from({ length: rows }, (_, row) => input().rowHeight(row));
    const full = whole.reduce((total, height) => total + height, 0) + GAP * (rows - 1);
    for (const from of [-900, 0, 2500, 9000, 17_000, 30_000]) {
      const at = input({ from, to: from + 2700 });
      const pieces = galleryPieces(at);
      expect(heightOf(pieces, at), `from ${String(from)}`).toBe(full);
      expect(pieces[0]).toMatchObject({ kind: 'blank', key: 'start' });
      expect(pieces.at(-1)).toMatchObject({ kind: 'blank', key: 'end' });
      // Rows are drawn whole: every run of items starts at a row's start.
      const drawn = items(pieces);
      expect(drawn.length % 4 === 0 || drawn.includes(240)).toBe(true);
    }
  });

  it('draws the rows reaching the band', () => {
    // Rows start at 12, 344, 636, 928: the band from 400 to 700 reaches rows 1 and 2.
    const drawn = items(galleryPieces(input({ from: 400, to: 700 })));
    expect(drawn).toEqual([4, 5, 6, 7, 8, 9, 10, 11]);
  });

  it('draws the rows near a pinned card wherever it is, and its whole row', () => {
    const drawn = items(galleryPieces(input({ pins: [161, -1] })));
    // Rows 0 to 2 reach the band; card 161 is in row 40, drawn with three rows on either side.
    expect(drawn.slice(0, 12)).toEqual(Array.from({ length: 12 }, (_, index) => index));
    expect(drawn.slice(12)).toEqual(Array.from({ length: 28 }, (_, index) => 148 + index));
  });

  it('lays out no blank of no rows', () => {
    const pieces = galleryPieces(input({ from: -900, to: 100_000 }));
    expect(pieces.filter((piece) => piece.kind === 'blank')).toEqual([
      { kind: 'blank', key: 'start', height: 0, rows: 0 },
      { kind: 'blank', key: 'end', height: 0, rows: 0 },
    ]);
  });
});

describe('the grid of a gallery', () => {
  it('is read from its computed style', () => {
    expect(
      gridOf({ gridTemplateColumns: '224px 224px 224px', rowGap: '16px', paddingTop: '16px' }),
    ).toEqual({ columns: 3, gap: 16, top: 16 });
  });

  it('has one column where nothing is laid out', () => {
    expect(gridOf({ gridTemplateColumns: '', rowGap: 'normal', paddingTop: '' })).toEqual({
      columns: 1,
      gap: 0,
      top: 0,
    });
  });
});
