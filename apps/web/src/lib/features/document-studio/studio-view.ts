/**
 * How the studio shows a document, as the reader sets it while the studio is
 * open: the page's width and zoom for a Word or Hangul document, the view of a
 * text file, and what the panel beside it holds.
 */

import type { Cell } from './studio-cells.ts';
import type { Block } from './studio-package.ts';

/** A page the width of A4 (794 px), or of A4 across (1123 px). */
export type PageWidth = 'a4' | 'wide';

/** The page's width in pixels at 100%, 96 to the inch. */
export const PAGE_WIDTHS: Readonly<Record<PageWidth, number>> = { a4: 794, wide: 1123 };

/** The zooms of the page, in percent: from 80% to 150%. */
export const ZOOMS: readonly number[] = [80, 90, 100, 110, 125, 150];

/** The zoom one step from `zoom` (-1 out, 1 in); a zoom not in `ZOOMS` steps from 100%. */
export function stepZoom(zoom: number, step: -1 | 1): number {
  const at = ZOOMS.indexOf(zoom);
  const next = Math.min(ZOOMS.length - 1, Math.max(0, (at < 0 ? ZOOMS.indexOf(100) : at) + step));
  return ZOOMS[next] ?? 100;
}

/** A text file edited, edited beside how it reads, or read. */
export type TextMode = 'edit' | 'split' | 'read';

/** What the panel beside the document holds. */
export type InspectorTab = 'outline' | 'versions';

/** What the page shows in order: a paragraph (by index), or a table, its rows' cells holding these. */
export type CanvasItem =
  | { readonly kind: 'block'; readonly index: number }
  | { readonly kind: 'table'; readonly key: string; readonly rows: CanvasItem[][][] };

/**
 * How many tables deep a table is drawn in the cell that holds it. One nested
 * deeper is drawn in the deepest cell drawn, after what comes before it there:
 * a page is never made thousands of tables deep.
 */
export const TABLES_DRAWN = 6;

/**
 * The paragraphs in order; those of a table's cells in their cell, the table
 * drawn where it first comes: on the page, or in the cell that holds it. A
 * table is known by its part and where it starts in it: two sections of a
 * Hangul document can each have one at the same place. A row or cell with no
 * paragraph shown (an object's anchor) is drawn empty, not skipped. Each cell
 * is placed once, without recursion, however deep its tables are.
 */
export function canvasItems(blocks: readonly Block[]): CanvasItem[] {
  const out: CanvasItem[] = [];
  const tables = new Map<string, CanvasItem[][][]>();
  /** What each cell holds, as drawn. */
  const holds = new Map<Cell, CanvasItem[]>();
  /** The cell each cell's table is drawn in; none for the page. */
  const drawnIn = new Map<Cell, Cell | undefined>();

  const holderOf = (cell: Cell): Cell | undefined => {
    // A cell whose table is in a table too deep to draw it in is drawn where that one is.
    const deeper: Cell[] = [];
    let each = cell;
    while (each.outer && each.outer.depth >= TABLES_DRAWN - 1 && !drawnIn.has(each)) {
      deeper.push(each);
      each = each.outer;
    }
    const holder = drawnIn.has(each) ? drawnIn.get(each) : each.outer;
    for (const one of [each, ...deeper]) drawnIn.set(one, holder);
    return holder;
  };

  /** What a cell holds: its table drawn, and those round it, where they first come. */
  const placed = (part: string, cell: Cell): CanvasItem[] => {
    const unplaced: Cell[] = [];
    for (let each: Cell | undefined = cell; each && !holds.has(each); each = holderOf(each))
      unplaced.push(each);
    for (const each of unplaced.reverse()) {
      const holder = holderOf(each);
      const into = (holder && holds.get(holder)) ?? out;
      const key = `${part}#${String(each.table)}`;
      let rows = tables.get(key);
      if (!rows) {
        rows = [];
        tables.set(key, rows);
        into.push({ kind: 'table', key, rows });
      }
      holds.set(each, ((rows[each.row] ??= [])[each.column] ??= []));
    }
    return holds.get(cell) ?? out;
  };

  blocks.forEach((block, index) => {
    (block.cell ? placed(block.part, block.cell) : out).push({ kind: 'block', index });
  });
  // Rows and cells with no paragraph are there, empty (the arrays have holes where they are).
  for (const rows of tables.values())
    for (let r = 0; r < rows.length; r += 1) {
      const row = (rows[r] ??= []);
      for (let c = 0; c < row.length; c += 1) row[c] ??= [];
    }
  return out;
}
