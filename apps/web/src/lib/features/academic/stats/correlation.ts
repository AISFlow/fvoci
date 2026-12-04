/**
 * Correlations (상관관계 행렬): Pearson's r of the values and Spearman's ρ
 * of their ranks, each over the rows where both variables are present
 * (pairwise deletion, as Stata's `pwcorr` and R's `use = "pairwise"`), with
 * the two-tailed p-value of t = r √((n − 2) / (1 − r²)) on n − 2 degrees of
 * freedom. A constant variable correlates with nothing: its r is NaN.
 *
 * A matrix sorts each column once and ranks each pair in linear time, and
 * reckons each pair once, so a matrix of 15 variables over 100,000 rows
 * takes a fraction of a second.
 */
import { twoTailedT } from './distributions.ts';
import { ascendingRows, isPresent, mean, ranksAt, type Cell } from './numeric.ts';

export interface Correlation {
  /** The coefficient, −1 to 1; NaN where it is undefined. */
  r: number;
  /** The rows both variables have. */
  n: number;
  /** The two-tailed p-value; NaN where there is no test. */
  p: number;
}

export type CorrelationMethod = 'pearson' | 'spearman';

/**
 * A column as its pairs read it: its cells and, for ranks, its present rows
 * in ascending order of value, and its ranks among all of them once a pair
 * that misses none of them has asked.
 */
interface Prepared {
  values: readonly Cell[];
  ascending: readonly number[];
  ranks?: Float64Array;
}

const prepare = (values: readonly Cell[], method: CorrelationMethod): Prepared => ({
  values,
  ascending: method === 'spearman' ? ascendingRows(values) : [],
});

/** Whether every value of `values` is the same one. */
function isConstant(values: readonly number[]): boolean {
  const first = values[0];
  return values.every((value) => value === first);
}

/**
 * The deviations of `values` from their mean, over the largest of them.
 * The mean is taken of the values less the first, which are exact where
 * they are close (1e16 and 1e16 + 2 keep their 2), and the scale keeps
 * their squares from overflowing at 1e200 or vanishing at 1e-200.
 */
function deviations(values: readonly number[]): number[] {
  const base = values[0] ?? 0;
  const offsets = values.map((value) => value - base);
  const centre = mean(offsets);
  const centred = offsets.map((offset) => offset - centre);
  let largest = 0;
  for (const value of centred) largest = Math.max(largest, Math.abs(value));
  return largest > 0 ? centred.map((value) => value / largest) : centred;
}

/**
 * Pearson's r of two lists of the same length, centred first; NaN when
 * either is constant. Whether one is constant is read from the values
 * themselves: a constant such as 0.05, which no binary fraction is, leaves
 * a residue of rounding in its centred sum of squares that is no variation.
 */
function pearsonOf(xs: readonly number[], ys: readonly number[]): number {
  if (isConstant(xs) || isConstant(ys)) return Number.NaN;
  const dxs = deviations(xs);
  const dys = deviations(ys);
  let sxy = 0;
  let sxx = 0;
  let syy = 0;
  for (let at = 0; at < dxs.length; at += 1) {
    const dx = dxs[at] ?? 0;
    const dy = dys[at] ?? 0;
    sxy += dx * dy;
    sxx += dx * dx;
    syy += dy * dy;
  }
  if (sxx === 0 || syy === 0) return Number.NaN;
  // Each deviation at most 1, so the product neither overflows nor vanishes,
  // and r is the same either way round. Rounding can carry a perfect
  // correlation a hair past ±1.
  return Math.max(-1, Math.min(1, sxy / Math.sqrt(sxx * syy)));
}

/** The p-value of r over n pairs. */
export function correlationP(r: number, n: number): number {
  if (Number.isNaN(r) || n < 3) return Number.NaN;
  if (Math.abs(r) === 1) return 0;
  return twoTailedT(r * Math.sqrt((n - 2) / (1 - r * r)), n - 2);
}

/** The correlation of two prepared columns over the rows where both are present. */
function correlatePrepared(x: Prepared, y: Prepared, method: CorrelationMethod): Correlation {
  const size = Math.min(x.values.length, y.values.length);
  const both = new Uint8Array(size);
  const rows: number[] = [];
  for (let row = 0; row < size; row += 1) {
    if (isPresent(x.values[row]) && isPresent(y.values[row])) {
      both[row] = 1;
      rows.push(row);
    }
  }
  const n = rows.length;
  if (n < 2) return { r: Number.NaN, n, p: Number.NaN };
  const read = (column: Prepared): number[] => {
    if (method === 'pearson') return rows.map((row) => column.values[row] ?? 0);
    // The ranks among the rows of the pair: the column's own when the pair has all its rows.
    const ranks =
      n === column.ascending.length
        ? (column.ranks ??= ranksAt(column.values, column.ascending, column.values.length))
        : ranksAt(
            column.values,
            column.ascending.filter((row) => both[row] === 1),
            size,
          );
    return rows.map((row) => ranks[row] ?? 0);
  };
  const r = pearsonOf(read(x), read(y));
  return { r, n, p: correlationP(r, n) };
}

/** The correlation of two columns by `method`. */
export function correlate(
  x: readonly Cell[],
  y: readonly Cell[],
  method: CorrelationMethod = 'pearson',
): Correlation {
  return correlatePrepared(prepare(x, method), prepare(y, method), method);
}

/**
 * The square matrix of correlations of `columns`, each cell by `method`; the
 * diagonal is 1 where the column varies. Each pair is reckoned once.
 */
export function correlationMatrix(
  columns: readonly (readonly Cell[])[],
  method: CorrelationMethod,
): Correlation[][] {
  const prepared = columns.map((values) => prepare(values, method));
  const matrix: Correlation[][] = prepared.map(() => []);
  prepared.forEach((x, i) => {
    for (let j = 0; j <= i; j += 1) {
      const y = prepared[j];
      if (!y) continue;
      const found = correlatePrepared(x, y, method);
      const cell = i === j && !Number.isNaN(found.r) ? { r: 1, n: found.n, p: 0 } : found;
      (matrix[i] ?? [])[j] = cell;
      (matrix[j] ?? [])[i] = cell;
    }
  });
  return matrix;
}
