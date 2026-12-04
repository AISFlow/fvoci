/**
 * The linear algebra of least squares, on column-major matrices (one
 * `Float64Array` per column), small enough to need nothing more than a
 * Gram–Schmidt QR factorization done twice per column ("twice is enough",
 * Giraud et al. 2005), triangular inverses, and a quadratic form solved
 * through a Cholesky factor.
 *
 * The collinearity guard: a column that the columns before it already span,
 * to within `COLLINEAR` of the length it is measured against (its own, or
 * its length about its mean where a constant is in the model), is left out
 * (Stata's "omitted because of collinearity", R's NA coefficient) instead of
 * making the cross product singular and every standard error meaningless.
 */

/** A column whose part outside the span of the columns before it is this small, relative to it, is collinear. */
export const COLLINEAR = 1e-9;

export type Column = Float64Array;

/** The QR factorization of the columns kept, and which columns were left out. */
export interface Factored {
  /** The indexes of the columns kept, in order. */
  kept: number[];
  /** The indexes of the columns left out as collinear. */
  omitted: number[];
  /** Orthonormal columns, one per kept column. */
  q: Column[];
  /** Upper triangular, `kept.length` square: `r[i][j]` for i ≤ j. */
  r: number[][];
}

/** The dot product of two columns. */
export function dot(a: Column, b: Column): number {
  let total = 0;
  for (let at = 0; at < a.length; at += 1) total += (a[at] ?? 0) * (b[at] ?? 0);
  return total;
}

/** Takes from `column` its projection on each of `basis`, adding the coefficients to `into`. */
function project(column: Column, basis: readonly Column[], into: number[]): void {
  basis.forEach((q, index) => {
    const coefficient = dot(q, column);
    into[index] = (into[index] ?? 0) + coefficient;
    for (let at = 0; at < column.length; at += 1)
      column[at] = (column[at] ?? 0) - coefficient * (q[at] ?? 0);
  });
}

/**
 * The thin QR factorization of `columns`, leaving out the collinear ones.
 * `scales` are the lengths a column is measured against, when it was
 * transformed (a fixed effect absorbed) after it was read: by default its own.
 */
export function factor(columns: readonly Column[], scales?: readonly number[]): Factored {
  const kept: number[] = [];
  const omitted: number[] = [];
  const q: Column[] = [];
  const r: number[][] = [];
  columns.forEach((source, index) => {
    const length = Math.sqrt(dot(source, source));
    const residual = Float64Array.from(source);
    const coefficients: number[] = [];
    project(residual, q, coefficients);
    project(residual, q, coefficients);
    const left = Math.sqrt(dot(residual, residual));
    const scale = scales?.[index] ?? length;
    if (length === 0 || scale === 0 || left <= COLLINEAR * scale) {
      omitted.push(index);
      return;
    }
    for (let at = 0; at < residual.length; at += 1) residual[at] = (residual[at] ?? 0) / left;
    coefficients.forEach((value, row) => {
      (r[row] ??= [])[q.length] = value;
    });
    (r[q.length] ??= [])[q.length] = left;
    kept.push(index);
    q.push(residual);
  });
  const size = q.length;
  const square = Array.from({ length: size }, (_, i) =>
    Array.from({ length: size }, (__, j) => (j >= i ? (r[i]?.[j] ?? 0) : 0)),
  );
  return { kept, omitted, q, r: square };
}

/** The inverse of an upper triangular matrix with a non-zero diagonal, by back substitution. */
export function invertUpper(r: readonly (readonly number[])[]): number[][] {
  const size = r.length;
  const inverse = Array.from({ length: size }, () => new Array<number>(size).fill(0));
  for (let col = 0; col < size; col += 1) {
    for (let row = col; row >= 0; row -= 1) {
      let value = row === col ? 1 : 0;
      for (let k = row + 1; k <= col; k += 1)
        value -= (r[row]?.[k] ?? 0) * (inverse[k]?.[col] ?? 0);
      const target = inverse[row];
      if (target) target[col] = value / (r[row]?.[row] ?? Number.NaN);
    }
  }
  return inverse;
}

/**
 * vᵀ M⁻¹ v for a symmetric positive definite M, as ‖L⁻¹ v‖² by M's Cholesky
 * factor L (no inverse is formed); undefined when M is not positive definite.
 */
export function inverseQuadratic(
  matrix: readonly (readonly number[])[],
  vector: readonly number[],
): number | undefined {
  const size = matrix.length;
  const lower = Array.from({ length: size }, () => new Array<number>(size).fill(0));
  for (let i = 0; i < size; i += 1) {
    const row = lower[i];
    if (!row) return undefined;
    for (let j = 0; j <= i; j += 1) {
      let value = matrix[i]?.[j] ?? 0;
      for (let k = 0; k < j; k += 1) value -= (row[k] ?? 0) * (lower[j]?.[k] ?? 0);
      if (i !== j) row[j] = value / (lower[j]?.[j] ?? Number.NaN);
      else if (value > 0) row[j] = Math.sqrt(value);
      else return undefined;
    }
  }
  // Forward substitution: w = L⁻¹ v, and vᵀ M⁻¹ v = wᵀ w.
  const solved: number[] = [];
  let total = 0;
  for (let i = 0; i < size; i += 1) {
    let value = vector[i] ?? 0;
    for (let k = 0; k < i; k += 1) value -= (lower[i]?.[k] ?? 0) * (solved[k] ?? 0);
    const w = value / (lower[i]?.[i] ?? Number.NaN);
    solved.push(w);
    total += w * w;
  }
  return total;
}
