/**
 * Where the cells of a table fall, as its markup is read (markup.ts): each
 * cell ends with a tab for every column it spans (HTML's `colspan`, Word's
 * `gridSpan`, Hangul's `colSpan`), and a cell spanning rows (`rowspan`,
 * Hangul's `rowSpan`) leaves its columns empty in the rows below, so that
 * a header spanning a currency cell and its amount, or two rows of a
 * header, stand over the cells they name. As in HTML, no cell spans rows
 * past the head, body or foot it is in. A table in a cell is read on its
 * own, the cell around it taken up again after it.
 *
 * Spans are bounded: a cell spans at most `MAX_SPAN` columns, a row's
 * columns covered from above are counted to `MAX_COLUMNS`, and all the
 * tabs that spans add to a file past one for each cell come to at most
 * `MAX_TEXT_CHARS`, so that a file of spans grows its text by no more than
 * what is read at all.
 */
import { MAX_TEXT_CHARS } from './limits.ts';

/** The most columns a cell spans; one spanning more is read as spanning this many. */
export const MAX_SPAN = 32;
/** The most rows a cell spans. */
const MAX_ROW_SPAN = 1000;
/** Columns past this are never covered from a row above. */
const MAX_COLUMNS = 64;

/** How many columns and rows a cell spans. */
export interface Span {
  columns: number;
  rows: number;
}

/** What a table writes to: the tabs that end its cells, and the lines that end its rows. */
export interface Collector {
  tabs: (count: number) => void;
  row: () => void;
  mark: (separator: '\n') => void;
}

/** A whole-number attribute, its prefix (`w:`, `hp:`) ignored, its value quoted or not. */
const attribute = (name: string): RegExp =>
  new RegExp(`(?<![\\w.:-])(?:[\\w.-]+:)?${name}\\s*=\\s*["']?\\s*(\\d{1,6})`, 'i');

const COLSPAN = attribute('colspan');
const ROWSPAN = attribute('rowspan');
const VAL = attribute('val');

/** `found` as a span of at least 1 and at most `most`: none, 0 and what is no number are 1. */
function bounded(found: RegExpExecArray | null, most: number): number {
  const count = Number(found?.[1] ?? 1);
  return Math.min(Math.max(count, 1), most);
}

/** The span that the attributes of a cell, a `gridSpan` or a `cellSpan` name. */
export function spanOf(attributes: string, name: string): Span {
  if (name === 'gridspan') return { columns: bounded(VAL.exec(attributes), MAX_SPAN), rows: 1 };
  return {
    columns: bounded(COLSPAN.exec(attributes), MAX_SPAN),
    rows: bounded(ROWSPAN.exec(attributes), MAX_ROW_SPAN),
  };
}

/** One table: the row and column its next cell takes, its columns covered from above, and its cell open. */
class Grid {
  open: Span | undefined;
  #row = 0;
  #column = 0;
  /** The last row each column is covered to by a cell above it. */
  readonly #covered: number[] = [];

  nextRow(): void {
    this.#row += 1;
    this.#column = 0;
  }

  /** A head, body or foot opens or closes: no cell spans rows past it, as in HTML. */
  clip(): void {
    this.#covered.length = 0;
  }

  /** Passes the columns from here that a cell above covers; how many. */
  passCovered(): number {
    const from = this.#column;
    while (this.#column < MAX_COLUMNS && (this.#covered[this.#column] ?? -1) >= this.#row) {
      this.#column += 1;
    }
    return this.#column - from;
  }

  /** Ends the cell open (or one never opened): the columns it spans; those below it covered. */
  close(): number {
    const { columns, rows } = this.open ?? { columns: 1, rows: 1 };
    this.open = undefined;
    const end = Math.min(this.#column + columns, MAX_COLUMNS);
    for (let column = this.#column; rows > 1 && column < end; column += 1) {
      this.#covered[column] = this.#row + rows - 1;
    }
    this.#column += columns;
    return columns;
  }
}

/** The tables being read, the innermost last, and the tabs their spans may still add. */
export class Tables {
  readonly #into: Collector;
  readonly #grids: Grid[] = [new Grid()];
  #spare = MAX_TEXT_CHARS;

  constructor(into: Collector) {
    this.#into = into;
  }

  get #grid(): Grid {
    return this.#grids.at(-1) ?? new Grid();
  }

  /** Whether a cell is open in the innermost table: a paragraph in it does not end the line. */
  get inCell(): boolean {
    return this.#grid.open !== undefined;
  }

  /** At most `count` tabs more than the tags write, while the budget lasts. */
  #extra(count: number): number {
    const given = Math.min(count, this.#spare);
    this.#spare -= given;
    return given;
  }

  /**
   * A cell's tag: `span` when it opens (an empty one ends at once), none when it closes. A
   * cell ends at its closing tag, or where the next opens when HTML leaves it open.
   */
  cell(span: Span | undefined, empty: boolean): void {
    const grid = this.#grid;
    if (span === undefined || grid.open) this.#into.tabs(1 + this.#extra(grid.close() - 1));
    if (span === undefined) return;
    this.#into.tabs(this.#extra(grid.passCovered()));
    grid.open = span;
    if (empty) this.#into.tabs(1 + this.#extra(grid.close() - 1));
  }

  /** A `gridSpan` or `cellSpan` in the cell open: its span. */
  span(span: Span): void {
    const grid = this.#grid;
    if (grid.open) grid.open = { columns: span.columns, rows: Math.max(grid.open.rows, span.rows) };
  }

  /** A row opens or closes: a cell left open ends with its line. */
  row(opens: boolean): void {
    const grid = this.#grid;
    if (grid.open) grid.close();
    if (opens) grid.nextRow();
    this.#into.row();
  }

  /** A table's head, body or foot opens or closes: its rows end, and their spans with them. */
  group(): void {
    this.row(false);
    this.#grid.clip();
  }

  /** A table opens or closes: its lines start and end a paragraph. */
  table(closing: boolean): void {
    if (!closing) this.#grids.push(new Grid());
    else if (this.#grids.length > 1) this.#grids.pop();
    this.#into.mark('\n');
  }
}
