/**
 * Fixed effects absorbed by demeaning (the within transformation): each
 * variable minus its mean within each level of each fixed effect, repeated
 * over the effects until nothing moves (the method of alternating
 * projections, as `reghdfe` does). One effect needs one pass. Two or more
 * are taken in symmetric sweeps (each effect in turn, then back again),
 * accelerated by conjugate gradients, `reghdfe`'s default (Correia 2017):
 * plain passes crawl where the effects meet sparsely (a worker and a firm,
 * an analyst and a firm), and stopping them early leaves the slopes wrong
 * without a sign. By Frisch–Waugh–Lovell the slopes, residuals and
 * heteroskedasticity-robust variances that follow are those of the
 * regression with a dummy for every level.
 *
 * What the effects span is constant over the rows that share all their
 * levels (a firm in a year: a cell), so the sweeps run over the cells'
 * means, weighted by their rows, and a sparse panel of 100,000 rows in a
 * few thousand cells sweeps as fast as a small one.
 *
 * A variable is first taken about its mean (which the effects hold anyway),
 * and its convergence is judged against the size of what is left, so a
 * level of 1e12 does not make a residue of 0.2 look like nothing. Whether it
 * converged is said, never assumed: a model whose effects do not converge
 * within `MAX_SWEEPS`, or within `MAX_WORK` over its cells, is not fitted.
 * Two or more effects are also drawn from a `Work` the caller may share among
 * every variable it absorbs (a study's models together), so that what each
 * is allowed does not add up to a minute.
 */
import type { Column } from './linalg.ts';

/** How far a pass may still move a value, relative to the variable's spread, when it has converged. */
const TOLERANCE = 1e-12;
/** The most sweeps one variable may take. */
export const MAX_SWEEPS = 10_000;
/**
 * The most cells times sweeps one variable may take: a model that does not
 * converge within it is given up in a second or two, not tens of them.
 */
const MAX_WORK = 5e7;

/**
 * What absorbing two or more effects may still take, in cells times sweeps,
 * shared by all that draw on it. One effect is a pass over the rows and takes
 * none of it.
 */
export interface Work {
  left: number;
  /** Whether a variable was given up for want of `left`, not for its own limit. */
  refused: boolean;
}

/** A `Work` of `limit` cells times sweeps, none yet refused. */
export const workOf = (limit: number): Work => ({ left: limit, refused: false });

/** The levels of one fixed effect, as indexes from 0, per kept row. */
export interface Levels {
  codes: Int32Array;
  count: number;
}

/** A variable with the effects absorbed, and whether it converged. */
export interface Absorbed {
  column: Column;
  converged: boolean;
}

/** The levels of `values` (one per kept row), coded in the order first seen. */
export function levelsOf(values: readonly string[]): Levels {
  const seen = new Map<string, number>();
  const codes = new Int32Array(values.length);
  values.forEach((value, row) => {
    let code = seen.get(value);
    if (code === undefined) {
      code = seen.size;
      seen.set(value, code);
    }
    codes[row] = code;
  });
  return { codes, count: seen.size };
}

/** Takes from `column` its mean within each level. */
function demeanOnce(column: Column, levels: Levels): void {
  const sums = new Float64Array(levels.count);
  const counts = new Float64Array(levels.count);
  for (let row = 0; row < column.length; row += 1) {
    const code = levels.codes[row] ?? 0;
    sums[code] = (sums[code] ?? 0) + (column[row] ?? 0);
    counts[code] = (counts[code] ?? 0) + 1;
  }
  for (let row = 0; row < column.length; row += 1) {
    const code = levels.codes[row] ?? 0;
    column[row] = (column[row] ?? 0) - (sums[code] ?? 0) / (counts[code] ?? 1);
  }
}

/** `column` about its mean, as a new column (twice, so what rounding left of the mean goes too). */
function centred(column: Column): Column {
  const result = Float64Array.from(column);
  for (let pass = 0; pass < 2; pass += 1) {
    let sum = 0;
    for (const value of result) sum += value;
    const centre = result.length > 0 ? sum / result.length : 0;
    for (let row = 0; row < result.length; row += 1) result[row] = (result[row] ?? 0) - centre;
  }
  return result;
}

/** An effect over the cells: its level per cell, the rows of each level, and room for its sums. */
interface CellLevels {
  codes: Int32Array;
  totals: Float64Array;
  sums: Float64Array;
}

/** The rows grouped by the levels they hold together: the cell of each row, the rows of each cell, and each effect over the cells. */
interface Cells {
  of: Int32Array;
  weights: Float64Array;
  effects: CellLevels[];
}

/** The cells of the effects, made once for all the variables of a model. */
const cellsKept = new WeakMap<readonly Levels[], Cells>();

function cellsOf(effects: readonly Levels[]): Cells {
  const kept = cellsKept.get(effects);
  if (kept) return kept;
  const rows = effects[0]?.codes.length ?? 0;
  const seen = new Map<string, number>();
  const of = new Int32Array(rows);
  const first: number[] = [];
  for (let row = 0; row < rows; row += 1) {
    const key = effects.map((levels) => levels.codes[row] ?? 0).join(',');
    let cell = seen.get(key);
    if (cell === undefined) {
      cell = seen.size;
      seen.set(key, cell);
      first.push(row);
    }
    of[row] = cell;
  }
  const weights = new Float64Array(seen.size);
  for (const cell of of) weights[cell] = (weights[cell] ?? 0) + 1;
  const made: Cells = {
    of,
    weights,
    effects: effects.map((levels) => {
      const codes = Int32Array.from(first, (row) => levels.codes[row] ?? 0);
      const totals = new Float64Array(levels.count);
      codes.forEach((code, cell) => {
        totals[code] = (totals[code] ?? 0) + (weights[cell] ?? 0);
      });
      return { codes, totals, sums: new Float64Array(levels.count) };
    }),
  };
  cellsKept.set(effects, made);
  return made;
}

/** Takes from the cells' `values` their mean within each level, weighted by rows; gives the largest change made. */
function demeanCells(values: Column, levels: CellLevels, weights: Float64Array): number {
  const { codes, totals, sums } = levels;
  sums.fill(0);
  for (let cell = 0; cell < values.length; cell += 1) {
    const code = codes[cell] ?? 0;
    sums[code] = (sums[code] ?? 0) + (weights[cell] ?? 0) * (values[cell] ?? 0);
  }
  let moved = 0;
  for (let code = 0; code < sums.length; code += 1) {
    const shift = (sums[code] ?? 0) / (totals[code] ?? 1);
    sums[code] = shift;
    moved = Math.max(moved, Math.abs(shift));
  }
  for (let cell = 0; cell < values.length; cell += 1) {
    values[cell] = (values[cell] ?? 0) - (sums[codes[cell] ?? 0] ?? 0);
  }
  return moved;
}

/** One pass over the effects; gives the largest change made. */
function pass(values: Column, cells: Cells): number {
  let moved = 0;
  for (const levels of cells.effects) {
    moved = Math.max(moved, demeanCells(values, levels, cells.weights));
  }
  return moved;
}

/** Writes into `out` what the symmetric sweep T takes from `vector`: (I − T) v, the part the effects span, in the limit. */
function taken(vector: Column, cells: Cells, out: Column): void {
  out.set(vector);
  const { effects, weights } = cells;
  for (const levels of effects) demeanCells(out, levels, weights);
  for (let at = effects.length - 2; at >= 0; at -= 1) {
    const levels = effects[at];
    if (levels) demeanCells(out, levels, weights);
  }
  for (let at = 0; at < out.length; at += 1) out[at] = (vector[at] ?? 0) - (out[at] ?? 0);
}

/** The inner product the projections are orthogonal in: each cell weighing as its rows. */
function weighted(a: Column, b: Column, weights: Float64Array): number {
  let total = 0;
  for (let at = 0; at < a.length; at += 1)
    total += (weights[at] ?? 0) * (a[at] ?? 0) * (b[at] ?? 0);
  return total;
}

/**
 * Takes from `values` the part the effects span, by conjugate gradients on
 * (I − T) z = (I − T) y for the symmetric sweep T (self-adjoint, and
 * positive definite on that span); gives the sweeps it took, at most `budget`.
 */
function conjugateGradients(values: Column, cells: Cells, tolerance: number, budget: number) {
  const size = values.length;
  const { weights } = cells;
  const spanned = new Float64Array(size);
  const residual = new Float64Array(size);
  taken(values, cells, residual);
  const direction = Float64Array.from(residual);
  const image = new Float64Array(size);
  // Weighted by rows, so the tolerance is one of a row's value.
  const rows = weights.reduce((total, weight) => total + weight, 0) || 1;
  const limit = tolerance * tolerance * rows;
  let squared = weighted(residual, residual, weights);
  let used = 1;
  while (used < budget && squared > limit) {
    taken(direction, cells, image);
    used += 1;
    const curvature = weighted(direction, image, weights);
    if (!(curvature > 0)) break;
    const step = squared / curvature;
    for (let at = 0; at < size; at += 1) {
      spanned[at] = (spanned[at] ?? 0) + step * (direction[at] ?? 0);
      residual[at] = (residual[at] ?? 0) - step * (image[at] ?? 0);
    }
    const next = weighted(residual, residual, weights);
    const ratio = next / squared;
    squared = next;
    for (let at = 0; at < size; at += 1) {
      direction[at] = (residual[at] ?? 0) + ratio * (direction[at] ?? 0);
    }
  }
  for (let at = 0; at < size; at += 1) values[at] = (values[at] ?? 0) - (spanned[at] ?? 0);
  return used;
}

/** The cells' means of `column`, with the effects absorbed from them; whether that converged. */
function absorbCells(
  column: Column,
  cells: Cells,
  tolerance: number,
  maxSweeps: number,
  work: Work | undefined,
) {
  const means = new Float64Array(cells.weights.length);
  for (let row = 0; row < column.length; row += 1) {
    const cell = cells.of[row] ?? 0;
    means[cell] = (means[cell] ?? 0) + (column[row] ?? 0);
  }
  for (let cell = 0; cell < means.length; cell += 1) {
    means[cell] = (means[cell] ?? 0) / (cells.weights[cell] ?? 1);
  }
  const values = Float64Array.from(means);
  const size = Math.max(1, values.length);
  const own = Math.min(maxSweeps, Math.ceil(MAX_WORK / size));
  // No more sweeps than the work left, taken from it as they are made. The sweep that tells
  // that a variable converged follows the last that was allowed, so what is left stops at 0.
  const allowed = work ? Math.min(own, Math.floor(work.left / size)) : own;
  let left = allowed;
  const done = (converged: boolean) => {
    if (work) {
      work.left = Math.max(0, work.left - (allowed - left) * size);
      if (!converged && allowed < own) work.refused = true;
    }
    return { means, values, converged };
  };
  if (allowed < 1 && allowed < own) return done(false);
  for (;;) {
    const moved = pass(values, cells);
    left -= 1;
    if (moved <= tolerance) return done(true);
    if (left <= 0) return done(false);
    // Below a tenth of the tolerance, so the pass after it has room to say it converged.
    left -= conjugateGradients(values, cells, tolerance * 0.1, left);
  }
}

/**
 * `column` with every one of `effects` absorbed, as a new column, and
 * whether it converged within `maxSweeps` (and `work`, where given, for two
 * effects or more). Converged means a whole pass over the effects moves no
 * value by more than `TOLERANCE` of the column's spread.
 */
export function absorb(
  column: Column,
  effects: readonly Levels[],
  maxSweeps: number = MAX_SWEEPS,
  work?: Work,
): Absorbed {
  const result = centred(column);
  const [only, ...others] = effects;
  if (!only) return { column: result, converged: true };
  if (others.length === 0) {
    demeanOnce(result, only);
    return { column: result, converged: true };
  }
  const spread = result.reduce((largest, value) => Math.max(largest, Math.abs(value)), 0);
  const cells = cellsOf(effects);
  const { means, values, converged } = absorbCells(
    result,
    cells,
    TOLERANCE * spread,
    maxSweeps,
    work,
  );
  // What the effects span is the same in every row of a cell: its mean less what is left of it.
  for (let row = 0; row < result.length; row += 1) {
    const cell = cells.of[row] ?? 0;
    result[row] = (result[row] ?? 0) - (means[cell] ?? 0) + (values[cell] ?? 0);
  }
  return { column: result, converged };
}

/** Whether every level of `fine` lies within one level of `coarse`: then `coarse` adds nothing to `fine`. */
function nestedIn(fine: Levels, coarse: Levels): boolean {
  const within = new Int32Array(fine.count).fill(-1);
  for (let row = 0; row < fine.codes.length; row += 1) {
    const code = fine.codes[row] ?? 0;
    const outer = coarse.codes[row] ?? 0;
    if ((within[code] ?? -1) === -1) within[code] = outer;
    else if (within[code] !== outer) return false;
  }
  return true;
}

/** The groups of rows two effects connect: a level of either joins the rows it holds. */
function connectedGroups(a: Levels, b: Levels): number {
  const parent = Int32Array.from({ length: a.count + b.count }, (_, node) => node);
  const root = (node: number): number => {
    let at = node;
    while (parent[at] !== at) {
      const up = parent[parent[at] ?? at] ?? at;
      parent[at] = up;
      at = up;
    }
    return at;
  };
  for (let row = 0; row < a.codes.length; row += 1) {
    const left = root(a.codes[row] ?? 0);
    const right = root(a.count + (b.codes[row] ?? 0));
    if (left !== right) parent[left] = right;
  }
  let groups = 0;
  for (let node = 0; node < parent.length; node += 1) if (root(node) === node) groups += 1;
  return groups;
}

/**
 * The degrees of freedom the effects take, the constant included: the rank
 * of their dummies. An effect whose every level lies within one level of
 * another (an industry over its firms, the same column twice) adds nothing
 * and is left out first. The two first of the rest take their levels less
 * one for each group of rows they connect, exactly (firm and year, however
 * unbalanced); each further effect its levels less one, which is an upper
 * bound past two effects: the dummies of a third can lie in the span of the
 * others' beyond the constant, which this does not look for, so the count
 * can pass the rank, and the residual degrees, and with them the errors,
 * are conservative, as `reghdfe`'s are past two effects.
 */
export function absorbedDegrees(effects: readonly Levels[]): number {
  const kept = effects.filter(
    (effect, index) =>
      !effects.some(
        (other, at) =>
          at !== index &&
          nestedIn(other, effect) &&
          // Of two that hold the same groups, the first is kept.
          !(at > index && nestedIn(effect, other)),
      ),
  );
  const [first, second, ...rest] = kept;
  if (!first) return 0;
  if (!second) return first.count;
  const two = first.count + second.count - connectedGroups(first, second);
  return rest.reduce((total, levels) => total + levels.count - 1, two);
}
