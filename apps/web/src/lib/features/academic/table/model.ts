/**
 * The publication table every engine builds and every exporter writes: a
 * three-line (삼선) table, a caption above, the header row or rows, the body,
 * and notes below. The three rules are implied by the shape: one above the
 * header, one under it, one under the body; there are no vertical rules and
 * no others, whatever the format.
 */

export type Align = 'left' | 'center' | 'right';

/** A cell: its text, and the significance stars that follow it (kept apart so a format can raise them). */
export interface TableCell {
  text: string;
  stars?: string;
}

export interface AcademicTable {
  /** The caption: "Table 1. Descriptive statistics". */
  caption: string;
  /** Header rows, each as wide as the body. */
  head: TableCell[][];
  body: TableCell[][];
  /** One per column. */
  align: Align[];
  /** Paragraphs under the bottom rule. */
  notes: string[];
}

/** A cell of plain text. */
export const cell = (text: string, stars?: string): TableCell =>
  stars ? { text, stars } : { text };

/** The cell's text with its stars, as plain text. */
export const plain = (value: TableCell): string => `${value.text}${value.stars ?? ''}`;

/** The number of columns of a table. */
export const widthOf = (table: AcademicTable): number => table.align.length;

/** The alignment of a statistical table: the labels left, the numbers centred. */
export const statisticsAlign = (columns: number): Align[] =>
  Array.from({ length: columns }, (_, index) => (index === 0 ? 'left' : 'center'));

/** The widths of the columns out of `total`: the labels' a little wider, the rest shared. */
export function columnWidths(columns: number, total: number): number[] {
  if (columns <= 1) return [total];
  const first = Math.round(total * Math.min(0.4, Math.max(0.22, 1.6 / (columns + 0.6))));
  const rest = Math.floor((total - first) / (columns - 1));
  return [first, ...Array.from({ length: columns - 1 }, () => rest)];
}
