/**
 * A window on a long gallery: which rows of its grid are drawn, and the
 * blank that stands for each run of those that are not.
 *
 * Past `WINDOW_FROM` cards a gallery draws the rows of its grid near what is
 * in sight and, wherever they are, those near the card the focus was in
 * last, the card whose menu is open and the card opened last
 * (column-window.ts and table-window.ts do the same for a column of a board
 * and for a table). Rows are drawn whole, so that a card stays in its column.
 * Each run of rows left out is one blank across the grid, as high as the rows
 * and the gaps between them: the grid puts its gap after the blank as it did
 * after the last of them. A blank of no rows is not laid out at all, or the
 * grid would put a gap after it.
 *
 * The items are the cards and, after them where the reader may add one, the
 * tile that adds a card.
 */
import { drawnRuns, type Run } from '../kanban/column-window.ts';

export { WINDOW_FROM } from '../table/table-window.ts';

/** How the grid is laid out, as the page reads it from its styles. */
export interface GalleryGrid {
  /** Cards side by side: at least one. */
  columns: number;
  /** The room between two rows, in pixels. */
  gap: number;
  /** The room above the first row, in pixels. */
  top: number;
}

export interface GalleryInput extends GalleryGrid {
  /** The items: the cards, and the tile that adds one where there is one. */
  count: number;
  /**
   * Draws only some rows. Otherwise every item is drawn and there are no
   * blanks: a short gallery stays as it always was.
   */
  windowed: boolean;
  /** How high the `row`th row of the grid is. */
  rowHeight: (row: number) => number;
  /** The rows within this band of the content (in pixels, from its top) are drawn. */
  from: number;
  to: number;
  /** Items whose rows are drawn, with the `NEAR` rows on either side; -1 for none. */
  pins: readonly number[];
}

/** What the grid draws, in order. */
export type GalleryPiece =
  | { kind: 'item'; index: number }
  /**
   * Stands for `rows` rows not drawn. A windowed gallery always has one at
   * either end (`start`, `end`), empty or not, the same two: were one taken
   * out while the window moves, the grid would lose its height for a moment.
   */
  | { kind: 'blank'; key: string; height: number; rows: number };

/** The rows a band reaches, of `rows` rows from `top` down, `gap` apart. */
function reached(input: GalleryInput, rows: number): Run {
  let first = rows;
  let end = rows;
  let y = input.top;
  for (let row = 0; row < rows; row += 1) {
    const height = input.rowHeight(row);
    if (first === rows && y + height > input.from) first = row;
    if (y >= input.to) {
      end = row;
      break;
    }
    y += height + input.gap;
  }
  return { first, end: Math.max(first, end) };
}

export function galleryPieces(input: GalleryInput): GalleryPiece[] {
  const columns = Math.max(1, input.columns);
  if (!input.windowed) {
    return Array.from({ length: input.count }, (_, index) => ({ kind: 'item', index }));
  }
  const rows = Math.ceil(input.count / columns);
  const pins = input.pins.map((index) => (index < 0 ? -1 : Math.floor(index / columns)));
  const runs = drawnRuns(rows, reached(input, rows), pins);
  const pieces: GalleryPiece[] = [];
  let blank: { row: number; height: number; rows: number } | undefined;
  const close = (): void => {
    if (!blank) return;
    const height = blank.height + input.gap * (blank.rows - 1);
    pieces.push({ kind: 'blank', key: String(blank.row), height, rows: blank.rows });
    blank = undefined;
  };
  let run = 0;
  for (let row = 0; row < rows; row += 1) {
    while ((runs[run]?.end ?? Infinity) <= row) run += 1;
    const current = runs[run];
    if (current && current.first <= row && row < current.end) {
      close();
      const end = Math.min(input.count, (row + 1) * columns);
      for (let index = row * columns; index < end; index += 1) pieces.push({ kind: 'item', index });
    } else {
      blank ??= { row, height: 0, rows: 0 };
      blank.height += input.rowHeight(row);
      blank.rows += 1;
    }
  }
  close();
  const first = pieces[0]?.kind === 'blank' ? pieces.shift() : undefined;
  const last = pieces.at(-1)?.kind === 'blank' ? pieces.pop() : undefined;
  return [edge(first, 'start'), ...pieces, edge(last, 'end')];
}

function edge(piece: GalleryPiece | undefined, key: 'start' | 'end'): GalleryPiece {
  return piece?.kind === 'blank' ? { ...piece, key } : { kind: 'blank', key, height: 0, rows: 0 };
}

/** How the grid is laid out, from its computed style; one column where nothing is laid out. */
export function gridOf(
  style: Pick<CSSStyleDeclaration, 'gridTemplateColumns' | 'rowGap' | 'paddingTop'>,
): GalleryGrid {
  const tracks = style.gridTemplateColumns.trim();
  return {
    columns: tracks === '' || tracks === 'none' ? 1 : tracks.split(/\s+/).length,
    gap: Number.parseFloat(style.rowGap) || 0,
    top: Number.parseFloat(style.paddingTop) || 0,
  };
}
