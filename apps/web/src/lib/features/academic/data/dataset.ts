/**
 * A dataset as the studio holds it: named columns, each kept as the text it
 * was read as and, where every present cell reads as a number, as numbers.
 *
 * A cell is missing when it is empty or one of the usual codes for it
 * (`NA`, `N/A`, `NaN`, `.`, `-`, `null`, `#N/A`). A number may carry
 * thousands separators (`1,234.5`), accounting parentheses for a negative
 * (`(12.5)`), a Unicode minus, or an exponent.
 */
import type { Delimited } from './delimited.ts';
import { isPresent, winsorize, type Cell, type WinsorTails } from '../stats/numeric.ts';

export interface DataColumn {
  name: string;
  /** The text of each row, trimmed. */
  text: string[];
  /** Whether every present cell is a number (and at least one is present). */
  numeric: boolean;
  /** The number of each row; null where missing or not a number. */
  values: Cell[];
}

export interface Dataset {
  columns: DataColumn[];
  rows: number;
}

const MISSING = new Set(['', 'na', 'n/a', 'nan', '.', '-', 'null', '#n/a', 'none']);
const GROUPED = /^[+-]?\d{1,3}(?:,\d{3})+(?:\.\d+)?$/;
const PLAIN = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i;

/** Whether the text of a cell is a code for a missing value. */
export const isMissingText = (text: string): boolean => MISSING.has(text.trim().toLowerCase());

/** The number a cell's text reads as; null when missing or not a number. */
export function readNumber(text: string): number | null {
  let value = text.trim().replaceAll('\u2212', '-');
  if (isMissingText(value)) return null;
  let sign = 1;
  if (/^\(.*\)$/.test(value)) {
    sign = -1;
    value = value.slice(1, -1).trim();
  }
  if (GROUPED.test(value)) value = value.replaceAll(',', '');
  if (!PLAIN.test(value)) return null;
  const number = sign * Number(value);
  return Number.isFinite(number) ? number : null;
}

/** A column from its name and the text of its rows. */
export function columnOf(name: string, text: readonly string[]): DataColumn {
  const values = text.map(readNumber);
  const presentText = text.filter((value) => !isMissingText(value));
  const numeric =
    presentText.length > 0 &&
    text.every((value, row) => isMissingText(value) || values[row] !== null);
  return { name, text: [...text], numeric, values };
}

/** The dataset of delimited text. */
export function datasetOf(delimited: Delimited): Dataset {
  return {
    rows: delimited.rows.length,
    columns: delimited.header.map((name, index) =>
      columnOf(
        name,
        delimited.rows.map((row) => row[index] ?? ''),
      ),
    ),
  };
}

/** The column named `name`. */
export const columnNamed = (dataset: Dataset, name: string): DataColumn | undefined =>
  dataset.columns.find((column) => column.name === name);

/** The names of the numeric columns. */
export const numericNames = (dataset: Dataset): string[] =>
  dataset.columns.filter((column) => column.numeric).map((column) => column.name);

/** Whether a column takes more than two values: an indicator (0 or 1) is not continuous. */
function continuous(values: readonly Cell[]): boolean {
  const seen = new Set<number>();
  for (const value of values) {
    if (isPresent(value)) seen.add(value);
    if (seen.size > 2) return true;
  }
  return false;
}

/**
 * The dataset with every continuous numeric column winsorized at `tails`
 * (the text is kept as read). An indicator is left as it is: pulled in, a
 * rare 1 would become a fraction.
 */
export function winsorized(dataset: Dataset, tails?: WinsorTails): Dataset {
  return {
    rows: dataset.rows,
    columns: dataset.columns.map((column) =>
      column.numeric && continuous(column.values)
        ? { ...column, values: winsorize(column.values, tails) }
        : column,
    ),
  };
}
