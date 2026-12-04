/**
 * Where a paragraph of a Word or Hangul document is in a table: the table,
 * the row, the cell, and, for a table in another table's cell, that cell.
 * The same in both formats: `tbl` holds `tr`, which holds `tc`.
 *
 * Each cell is told once, for all of its paragraphs, and where each row is in
 * its table (and each cell in its row) is counted once for the table (and the
 * row): a table of thousands of rows, or tables nested thousands deep, are
 * read in a time that grows as they do. Nothing here recurses.
 */
import { elementsOf, type XmlElement } from './studio-xml.ts';

export interface Cell {
  /** Where its table starts in the part: the table's name there. */
  readonly table: number;
  readonly row: number;
  readonly column: number;
  /** The cell its table is in, for a table in a table. */
  readonly outer?: Cell | undefined;
  /** How many tables its table is in: 0 for one in the part's own flow. */
  readonly depth: number;
}

/** The cell an element is in, nearest first. */
function cellAround(element: XmlElement): XmlElement | undefined {
  let cell = element.parent;
  while (cell && cell.local !== 'tc') cell = cell.parent;
  return cell;
}

/** The cells of one part's tables, told as its paragraphs ask. */
export class CellPlaces {
  /** Each cell told, by its element; undefined for one in no table's row. */
  readonly #told = new Map<XmlElement, Cell | undefined>();
  /** Where each of an element's children of a kind is among them, counted once. */
  readonly #places = new Map<XmlElement, Map<XmlElement, number>>();

  /** The cell a paragraph is in; undefined for one in no table. */
  of(paragraph: XmlElement): Cell | undefined {
    const own = cellAround(paragraph);
    // The cells round it not told yet, its own first, then told from the outermost in.
    const untold: XmlElement[] = [];
    let cell = own;
    while (cell && !this.#told.has(cell)) {
      untold.push(cell);
      const table = cell.parent?.parent;
      cell = table && cellAround(table);
    }
    let outer = cell && this.#told.get(cell);
    for (const each of untold.reverse()) {
      outer = this.#tell(each, outer);
      this.#told.set(each, outer);
    }
    return own && this.#told.get(own);
  }

  #tell(cell: XmlElement, outer: Cell | undefined): Cell | undefined {
    const row = cell.parent;
    const table = row?.parent;
    if (row?.local !== 'tr' || table?.local !== 'tbl') return undefined;
    return {
      table: table.start,
      row: this.#place(table, 'tr', row),
      column: this.#place(row, 'tc', cell),
      outer,
      depth: outer ? outer.depth + 1 : 0,
    };
  }

  /** Where `child` is among the children of `parent` named `local`. */
  #place(parent: XmlElement, local: string, child: XmlElement): number {
    let places = this.#places.get(parent);
    if (!places) {
      places = new Map();
      for (const each of elementsOf(parent))
        if (each.local === local) places.set(each, places.size);
      this.#places.set(parent, places);
    }
    return places.get(child) ?? -1;
  }
}
