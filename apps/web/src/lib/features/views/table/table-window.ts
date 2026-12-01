/**
 * A window on a long table: which of its rows are drawn, and the blank that
 * stands for each run of those that are not.
 *
 * A table of thousands of rows drawn whole is most of the cost of opening
 * and scrolling it. Past `WINDOW_FROM` rows a table draws those near what is
 * in sight and, wherever they are, those near the row the keyboard was in
 * last, the one being edited, the one a dragged row would land before, the
 * one whose menu is open and the card opened last, and every row being
 * dragged (column-window.ts does the same for a column of a board). The
 * heading row, the group headings, the rows that add a card and the row of
 * totals are always drawn. Each run of rows left out is one blank, inside
 * its group, as high as they would be: as high as each was when last drawn,
 * or as the rows are taken to be before then.
 *
 * A row is counted for a drag (`at`) as the drag counts it: among the rows
 * of its group that are not being dragged.
 */
import { drawnRuns, type Run } from '../kanban/column-window.ts';

/** A table of more rows than this is drawn in part. */
export const WINDOW_FROM = 80;

/** A group of rows, as the window needs to know it. */
export interface WindowList {
  id: string;
  /** The group has a heading row, which is always drawn. */
  header: boolean;
  /** The cards of its rows, in order. */
  rows: readonly string[];
  /** The group ends with a row that adds a card, always drawn. */
  add: boolean;
}

/** What a group draws between its heading and the row that adds a card. */
export type TablePiece =
  /**
   * The row of `rows[index]`. `at`: its place among the rows of the group
   * that are not being dragged (-1 for one that is); `rowIndex`: its
   * `aria-rowindex`.
   */
  | { kind: 'row'; index: number; at: number; rowIndex: number }
  /**
   * Stands for `rows` rows not drawn. A windowed group always has one blank
   * at either end (`start`, `end`), empty or not: were one taken out while
   * the window moves, the table would lose its height for a moment, and a
   * browser may scroll it back up.
   */
  | { kind: 'blank'; key: string; height: number; rows: number };

export interface ListLayout {
  /** The `aria-rowindex` of the group's heading, 0 for none. */
  headerIndex: number;
  pieces: TablePiece[];
  /** The `aria-rowindex` of the row that adds a card, 0 for none. */
  addIndex: number;
}

export interface TableLayout {
  lists: ListLayout[];
  /** The `aria-rowindex` of the row that adds a card to no group, 0 for none. */
  looseAddIndex: number;
  /** The `aria-rowindex` of the row of totals, the last. */
  totalsIndex: number;
  /** Every row of the table, drawn or not: its `aria-rowcount`. */
  rowCount: number;
}

export interface WindowInput {
  lists: readonly WindowList[];
  /** A row that adds a card to no group follows the groups. */
  looseAdd: boolean;
  /**
   * Draws only some rows. Otherwise every row is drawn and there are no
   * blanks: a short table stays as it always was.
   */
  windowed: boolean;
  /** How high a row is: a card's by its id, a heading `group:<list>`, an adding row `add:<list>`. */
  height: (key: string) => number;
  /** Where the first group starts, down the content: under the heading row. */
  top: number;
  /** The rows within this band of the content (in pixels, from its top) are drawn. */
  from: number;
  to: number;
  /** Cards whose rows are drawn, with the `NEAR` rows on either side. */
  pins: readonly (string | undefined)[];
  /** Cards being dragged: drawn, and not counted in `at`. */
  dragged: readonly string[];
}

/** The rows a band reaches, of rows starting at `y` with heights `heights`. */
function reached(heights: readonly number[], y: number, from: number, to: number): Run {
  let first = heights.length;
  let end = heights.length;
  let top = y;
  for (const [index, height] of heights.entries()) {
    const bottom = top + height;
    if (first === heights.length && bottom > from) first = index;
    if (top >= to) {
      end = index;
      break;
    }
    top = bottom;
  }
  return { first, end: Math.max(first, end) };
}

/** The pieces of one group: its rows drawn, and blanks for the runs of the others. */
function piecesOf(
  rows: readonly string[],
  heights: readonly number[],
  runs: readonly Run[] | undefined,
  dragged: ReadonlySet<string>,
  firstIndex: number,
): TablePiece[] {
  const pieces: TablePiece[] = [];
  let at = 0;
  let run = 0;
  let blank: { index: number; height: number; rows: number } | undefined;
  const close = (): void => {
    if (!blank) return;
    pieces.push({
      kind: 'blank',
      key: String(blank.index),
      height: blank.height,
      rows: blank.rows,
    });
    blank = undefined;
  };
  for (const [index, cardId] of rows.entries()) {
    while (runs && (runs[run]?.end ?? Infinity) <= index) run += 1;
    const current = runs?.[run];
    const away = dragged.has(cardId);
    if (!runs || (current && current.first <= index && index < current.end)) {
      close();
      pieces.push({ kind: 'row', index, at: away ? -1 : at, rowIndex: firstIndex + index });
    } else {
      blank ??= { index, height: 0, rows: 0 };
      blank.height += heights[index] ?? 0;
      blank.rows += 1;
    }
    if (!away) at += 1;
  }
  close();
  if (!runs) return pieces;
  const first = pieces[0]?.kind === 'blank' ? pieces.shift() : undefined;
  const last = pieces.at(-1)?.kind === 'blank' ? pieces.pop() : undefined;
  return [edge(first, 'start'), ...pieces, edge(last, 'end')];
}

function edge(piece: TablePiece | undefined, key: 'start' | 'end'): TablePiece {
  return piece?.kind === 'blank' ? { ...piece, key } : { kind: 'blank', key, height: 0, rows: 0 };
}

/** What the table draws: for each group its pieces, and where each row stands among all of them. */
export function tableLayout(input: WindowInput): TableLayout {
  const dragged = new Set(input.dragged);
  const lists: ListLayout[] = [];
  // The heading row is the first row of the grid.
  let rowIndex = 2;
  let y = input.top;
  for (const list of input.lists) {
    let headerIndex = 0;
    if (list.header) {
      headerIndex = rowIndex;
      rowIndex += 1;
      y += input.height(`group:${list.id}`);
    }
    const heights = list.rows.map((cardId) => input.height(cardId));
    let runs: Run[] | undefined;
    if (input.windowed) {
      const inSight = reached(heights, y, input.from, input.to);
      const at = new Map(list.rows.map((cardId, index) => [cardId, index]));
      const pins = [...input.pins, ...input.dragged].map((cardId) =>
        cardId === undefined ? -1 : (at.get(cardId) ?? -1),
      );
      runs = drawnRuns(list.rows.length, inSight, pins);
    }
    lists.push({
      headerIndex,
      pieces: piecesOf(list.rows, heights, runs, dragged, rowIndex),
      addIndex: list.add ? rowIndex + list.rows.length : 0,
    });
    rowIndex += list.rows.length + (list.add ? 1 : 0);
    for (const height of heights) y += height;
    if (list.add) y += input.height(`add:${list.id}`);
  }
  const looseAddIndex = input.looseAdd ? rowIndex : 0;
  if (input.looseAdd) rowIndex += 1;
  return { lists, looseAddIndex, totalsIndex: rowIndex, rowCount: rowIndex };
}

/**
 * The band of the content to draw, kept while what is in sight stays half a
 * screen inside it, and otherwise a screen above what is in sight and one
 * below: the window moves every half screen of scrolling, not every pixel.
 */
export function bandFor(
  band: { from: number; to: number } | undefined,
  scrollTop: number,
  viewHeight: number,
): { from: number; to: number } {
  // jsdom lays nothing out: a screen is taken to be 800 pixels there.
  const screen = viewHeight || 800;
  const margin = screen / 2;
  if (band && scrollTop - margin >= band.from && scrollTop + screen + margin <= band.to)
    return band;
  return { from: scrollTop - screen, to: scrollTop + 2 * screen };
}
