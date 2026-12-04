/**
 * The arithmetic every table of the studio stands on: a column of a dataset
 * is a list of cells, each a finite number or missing (`null`). Nothing here
 * keeps a NaN or an infinity: they are missing values, as Stata and R's
 * `na.rm` treat them, so one bad cell never turns a whole statistic into NaN.
 *
 * Quantiles are linear interpolations between order statistics (Hyndman and
 * Fan's type 7: R's default, Excel's `PERCENTILE.INC`, NumPy's `linear`).
 */

/** One cell of a numeric column: a finite number, or missing. */
export type Cell = number | null;

/** Whether `value` is a number that statistics can use. */
export function isPresent(value: Cell | undefined): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

/** The present values of a column, in order. */
export function present(values: readonly Cell[]): number[] {
  return values.filter(isPresent);
}

/** The arithmetic mean; NaN for no values. Compensated (Neumaier) so long columns keep their digits. */
export function mean(values: readonly number[]): number {
  if (values.length === 0) return Number.NaN;
  return sum(values) / values.length;
}

/** The sum, compensated (Neumaier's variant of Kahan's summation). */
export function sum(values: readonly number[]): number {
  let total = 0;
  let carry = 0;
  for (const value of values) {
    const next = total + value;
    carry += Math.abs(total) >= Math.abs(value) ? total - next + value : value - next + total;
    total = next;
  }
  return total + carry;
}

/** The sample variance (divisor n − 1), in two passes; NaN for fewer than two values. */
export function variance(values: readonly number[]): number {
  if (values.length < 2) return Number.NaN;
  const centre = mean(values);
  return sum(values.map((value) => (value - centre) ** 2)) / (values.length - 1);
}

/** The sample standard deviation; NaN for fewer than two values. */
export function standardDeviation(values: readonly number[]): number {
  return Math.sqrt(variance(values));
}

/** The values from smallest to largest, as a new list. */
export function sorted(values: readonly number[]): number[] {
  return [...values].sort((a, b) => a - b);
}

/** The `p` quantile (0 ≤ p ≤ 1) of values already sorted ascending, type 7; NaN for none. */
export function quantileSorted(ascending: readonly number[], p: number): number {
  const count = ascending.length;
  if (count === 0 || !(p >= 0 && p <= 1)) return Number.NaN;
  const at = (count - 1) * p;
  const below = Math.floor(at);
  const low = ascending[below] ?? Number.NaN;
  const high = ascending[Math.min(below + 1, count - 1)] ?? low;
  // Equal neighbours give exactly that value, with no rounding from the interpolation.
  return low === high ? low : low + (at - below) * (high - low);
}

/** The rows of the present values of `values`, from the smallest value to the largest. */
export function ascendingRows(values: readonly Cell[]): number[] {
  const rows: number[] = [];
  values.forEach((value, row) => {
    if (isPresent(value)) rows.push(row);
  });
  return rows.sort((a, b) => (values[a] ?? 0) - (values[b] ?? 0));
}

/**
 * The ranks from 1 of the values at `rows` (rows of `values` in ascending
 * order of value), by row, in a list `size` long; ties are given the mean of
 * the ranks they span ("fractional" ranking, as Spearman's coefficient
 * wants). Linear: the sorting was done once, by `ascendingRows`.
 */
export function ranksAt(
  values: readonly Cell[],
  rows: readonly number[],
  size: number,
): Float64Array {
  const ranks = new Float64Array(size);
  let start = 0;
  while (start < rows.length) {
    const value = values[rows[start] ?? 0];
    let end = start;
    while (end + 1 < rows.length && values[rows[end + 1] ?? 0] === value) end += 1;
    const rank = (start + end) / 2 + 1;
    for (let at = start; at <= end; at += 1) ranks[rows[at] ?? 0] = rank;
    start = end + 1;
  }
  return ranks;
}

/** The tails cut by winsorizing: the 1st and 99th percentiles unless given. */
export interface WinsorTails {
  lower: number;
  upper: number;
}

export const DEFAULT_TAILS: WinsorTails = { lower: 0.01, upper: 0.99 };

/**
 * The column with every present value pulled in to its `lower` and `upper`
 * quantiles (the 1% and 99% winsorizing of empirical accounting and finance),
 * the cut points read from the present values alone. Missing cells stay
 * missing; a column of fewer than two present values is given back as it is.
 */
export function winsorize(values: readonly Cell[], tails: WinsorTails = DEFAULT_TAILS): Cell[] {
  const ascending = sorted(present(values));
  if (ascending.length < 2) return values.map((value) => (isPresent(value) ? value : null));
  const low = quantileSorted(ascending, tails.lower);
  const high = quantileSorted(ascending, tails.upper);
  return values.map((value) => (isPresent(value) ? Math.min(high, Math.max(low, value)) : null));
}
