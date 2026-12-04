/**
 * Ordinary least squares for the regression table (다중회귀분석): the
 * coefficients, their classical or heteroskedasticity-robust (HC1: White's
 * estimator scaled by n / (n − k), Stata's `vce(robust)`) standard errors,
 * t statistics and two-tailed p-values on n − k degrees of freedom, R²,
 * adjusted R², and the F test that every slope shown is zero (a Wald test
 * with the chosen variance, which for classical errors and no fixed effects
 * is the usual overall F).
 *
 * Rows missing any variable of the model are left out (listwise deletion).
 * Fixed effects are absorbed (absorb.ts) and their constant with them, so a
 * model with fixed effects reports no constant; one whose effects do not
 * converge is not fitted. A regressor the others span is reported as
 * omitted (linalg.ts). The constant is told from the regressors by a flag,
 * never by its name: a column of the data may be called `_cons` too.
 */
import { absorb, absorbedDegrees, levelsOf, type Levels, type Work } from './absorb.ts';
import { twoTailedT, upperF } from './distributions.ts';
import {
  dot,
  factor,
  inverseQuadratic,
  invertUpper,
  type Column,
  type Factored,
} from './linalg.ts';
import { isPresent, mean, type Cell } from './numeric.ts';

export type Vce = 'classical' | 'hc1';

export interface Regressor {
  name: string;
  values: readonly Cell[];
}

export interface FixedEffect {
  name: string;
  /** The level of each row; null or empty where it is missing. */
  values: readonly (string | null)[];
}

export interface OlsSpec {
  y: readonly Cell[];
  regressors: readonly Regressor[];
  fixedEffects?: readonly FixedEffect[];
  /** True unless given; ignored with fixed effects, which hold the constant. */
  intercept?: boolean;
  vce: Vce;
  /** The most sweeps absorbing the fixed effects may take for one variable (absorb.ts). */
  maxSweeps?: number;
  /** What absorbing two fixed effects or more may take, shared with the models that are given the same. */
  work?: Work | undefined;
}

/** The name the constant is reported under; a regressor may have it too, so `intercept` tells them apart. */
export const CONSTANT = '_cons';

export interface Coefficient {
  name: string;
  /** Whether this is the model's constant rather than a regressor (whatever either is called). */
  intercept: boolean;
  estimate: number;
  se: number;
  t: number;
  p: number;
  /** Left out as collinear: no estimate. */
  omitted: boolean;
}

export interface OlsFit {
  ok: true;
  coefficients: Coefficient[];
  n: number;
  /** The parameters estimated, absorbed fixed effects and the constant included. */
  k: number;
  dfResidual: number;
  r2: number;
  adjR2: number;
  f: number;
  fDf: [number, number];
  fP: number;
  vce: Vce;
  fixedEffects: string[];
}

/**
 * Why a model was not fitted: no regressors; no degree of freedom left; every
 * regressor spanned, by zeros or by the fixed effects that absorb it, while
 * degrees remain (`collinear`); or fixed effects that did not converge.
 */
export type OlsProblem = 'no-regressors' | 'too-few-observations' | 'collinear' | 'not-converged';

export type OlsResult = OlsFit | { ok: false; problem: OlsProblem; n: number };

/** The rows where the outcome, every regressor and every fixed effect are present. */
function usableRows(spec: OlsSpec): number[] {
  const rows: number[] = [];
  for (let row = 0; row < spec.y.length; row += 1) {
    const complete =
      isPresent(spec.y[row]) &&
      spec.regressors.every((x) => isPresent(x.values[row])) &&
      (spec.fixedEffects ?? []).every((fe) => (fe.values[row] ?? '') !== '');
    if (complete) rows.push(row);
  }
  return rows;
}

/** The design: its columns, their names, the lengths they are measured against, and the outcome. */
interface Design {
  names: string[];
  columns: Column[];
  scales: number[];
  /** Whether the first column is the constant. */
  constant: boolean;
  y: Column;
  absorbed: number;
  hasConstant: boolean;
}

/**
 * The length a regressor is measured against where the model has a constant
 * (its own or its fixed effects'): its length about its mean, since the
 * constant spans the rest, so 1e12 ± 1,000 varies as much as ±1,000 does,
 * and 1e12 + 0.01 · k as 0.01 · k. None when it does not vary: read from
 * its values, since a constant such as 0.05 keeps a residue of rounding
 * about its mean. The mean is taken of the values less the first, which
 * are exact where they are close: a level of 1e12 rounds no spread away.
 */
function spreadOf(column: Column): number {
  let lowest = Number.POSITIVE_INFINITY;
  let highest = Number.NEGATIVE_INFINITY;
  for (const value of column) {
    lowest = Math.min(lowest, value);
    highest = Math.max(highest, value);
  }
  if (!(highest > lowest)) return 0;
  const base = column[0] ?? 0;
  const offsets = Array.from(column, (value) => value - base);
  const centre = mean(offsets);
  let about = 0;
  for (const offset of offsets) about += (offset - centre) ** 2;
  return Math.sqrt(about);
}

/** The fixed effects of the rows used, and the degrees of freedom their dummies take (the constant too). */
interface Effects {
  levels: Levels[];
  absorbed: number;
}

function effectsOf(spec: OlsSpec, rows: readonly number[]): Effects {
  const levels = (spec.fixedEffects ?? []).map((fe) =>
    levelsOf(rows.map((row) => fe.values[row] ?? '')),
  );
  return { levels, absorbed: absorbedDegrees(levels) };
}

/** The design of the model; undefined when its fixed effects did not converge. */
function design(spec: OlsSpec, rows: readonly number[], effects: Effects): Design | undefined {
  const pick = (values: readonly Cell[]): Column =>
    Float64Array.from(rows, (row) => values[row] ?? 0);
  const raw = spec.regressors.map((x) => pick(x.values));
  const names = spec.regressors.map((x) => x.name);
  if (effects.levels.length > 0) {
    const columns: Column[] = [];
    // The outcome last; the first that does not converge ends the model.
    for (const column of [...raw, pick(spec.y)]) {
      const absorbed = absorb(column, effects.levels, spec.maxSweeps, spec.work);
      if (!absorbed.converged) return undefined;
      columns.push(absorbed.column);
    }
    const y = columns.pop() ?? new Float64Array(rows.length);
    return {
      names,
      columns,
      scales: raw.map(spreadOf),
      constant: false,
      y,
      absorbed: effects.absorbed,
      hasConstant: true,
    };
  }
  const constant = spec.intercept !== false;
  const ones = constant ? [new Float64Array(rows.length).fill(1)] : [];
  const lengthOf = (column: Column) =>
    constant ? spreadOf(column) : Math.sqrt(dot(column, column));
  return {
    names: [...(constant ? [CONSTANT] : []), ...names],
    columns: [...ones, ...raw],
    scales: [...ones.map(() => Math.sqrt(rows.length)), ...raw.map(lengthOf)],
    constant,
    y: pick(spec.y),
    absorbed: 0,
    hasConstant: constant,
  };
}

/** y's coordinates on the orthonormal columns (Qᵀy), and what is left of it (y − QQᵀy): both taken twice. */
function projected(q: readonly Column[], y: Column): { coordinates: number[]; residuals: Column } {
  const residuals = Float64Array.from(y);
  const coordinates = q.map(() => 0);
  for (let pass = 0; pass < 2; pass += 1) {
    q.forEach((column, at) => {
      const coordinate = dot(column, residuals);
      coordinates[at] = (coordinates[at] ?? 0) + coordinate;
      for (let row = 0; row < residuals.length; row += 1)
        residuals[row] = (residuals[row] ?? 0) - coordinate * (column[row] ?? 0);
    });
  }
  return { coordinates, residuals };
}

/** The rows of (XᵀX)⁻¹Xᵀ = R⁻¹Qᵀ, one per kept column. */
function projections(factored: Factored, inverse: readonly (readonly number[])[]): Column[] {
  const rows = factored.q[0]?.length ?? 0;
  return inverse.map((row) => {
    const out = new Float64Array(rows);
    row.forEach((weight, l) => {
      const q = factored.q[l];
      if (weight === 0 || !q) return;
      for (let at = 0; at < rows; at += 1) out[at] = (out[at] ?? 0) + weight * (q[at] ?? 0);
    });
    return out;
  });
}

/** The variance matrix of the estimates, by `vce`. */
function varianceOf(
  rows: readonly Column[],
  residuals: Column,
  dfResidual: number,
  vce: Vce,
): number[][] {
  const n = residuals.length;
  if (vce === 'classical') {
    const s2 = dot(residuals, residuals) / dfResidual;
    // (XᵀX)⁻¹ = A Aᵀ for A = (XᵀX)⁻¹Xᵀ.
    return rows.map((a) => rows.map((b) => s2 * dot(a, b)));
  }
  return weightedProducts(rows, residuals, n / dfResidual);
}

/** scale · AᵀΩA for the columns `a` and Ω the squared residuals on the diagonal. */
function weightedProducts(a: readonly Column[], residuals: Column, scale: number): number[][] {
  const squared = residuals.map((e) => e * e);
  return a.map((left) =>
    a.map((right) => {
      let total = 0;
      for (let at = 0; at < squared.length; at += 1)
        total += (left[at] ?? 0) * (right[at] ?? 0) * (squared[at] ?? 0);
      return scale * total;
    }),
  );
}

/**
 * The Wald F that every slope is zero, from y's coordinates `c` on the
 * orthonormal columns. The slopes come after the constant, so their
 * estimates are R_SS⁻¹ c_S and their variance R_SS⁻¹ M R_SS⁻ᵀ, and the Wald
 * statistic is c_Sᵀ M⁻¹ c_S with M = s²I (classical) or (n / df) Q_Sᵀ Ω Q_S
 * (HC1). Nothing as ill-conditioned as the slopes' variance is inverted, so
 * two near-collinear regressors keep the F's digits.
 */
function waldF(
  coordinates: readonly number[],
  factored: Factored,
  residuals: Column,
  slopes: readonly number[],
  df: number,
  vce: Vce,
) {
  const count = slopes.length;
  const fDf: [number, number] = [count, df];
  const c = slopes.map((at) => coordinates[at] ?? 0);
  const q = slopes.map((at) => factored.q[at] ?? new Float64Array(residuals.length));
  const s2 = dot(residuals, residuals) / df;
  const meat =
    vce === 'classical'
      ? slopes.map((_, i) => slopes.map((__, j) => (i === j ? s2 : 0)))
      : weightedProducts(q, residuals, residuals.length / df);
  const quad = count > 0 ? inverseQuadratic(meat, c) : undefined;
  if (quad === undefined) return { f: Number.NaN, fDf, fP: Number.NaN };
  const f = quad / count;
  return { f, fDf, fP: upperF(f, count, df) };
}

/** Fits the model. */
export function ols(spec: OlsSpec): OlsResult {
  if (spec.regressors.length === 0) return { ok: false, problem: 'no-regressors', n: 0 };
  const rows = usableRows(spec);
  const n = rows.length;
  const effects = effectsOf(spec, rows);
  // Their dummies alone may take every row: said before a variable is absorbed, which is what
  // takes the time, and the answer is the same.
  if (n - effects.absorbed <= 0) return { ok: false, problem: 'too-few-observations', n };
  const built = design(spec, rows, effects);
  if (!built) return { ok: false, problem: 'not-converged', n };
  const factored = factor(built.columns, built.scales);
  const k = factored.kept.length + built.absorbed;
  const dfResidual = n - k;
  if (dfResidual <= 0) return { ok: false, problem: 'too-few-observations', n };
  // Nothing of any regressor is left of the effects (or of the zeros it is): not for want of rows.
  if (factored.kept.length === 0) return { ok: false, problem: 'collinear', n };
  const { coordinates, residuals } = projected(factored.q, built.y);
  const inverse = invertUpper(factored.r);
  // b = R⁻¹ Qᵀy.
  const estimates = inverse.map((row) =>
    row.reduce((total, weight, l) => total + weight * (coordinates[l] ?? 0), 0),
  );
  const variance = varianceOf(projections(factored, inverse), residuals, dfResidual, spec.vce);
  const coefficients = coefficientsOf(built, factored, estimates, variance, dfResidual);
  // The constant, where there is one, is the first column, and always kept.
  const slopes = factored.kept.flatMap((column, at) =>
    built.constant && column === 0 ? [] : [at],
  );
  const fit = goodness(spec, rows, residuals, built.hasConstant, n, k);
  return {
    ok: true,
    coefficients,
    n,
    k,
    dfResidual,
    ...fit,
    ...waldF(coordinates, factored, residuals, slopes, dfResidual, spec.vce),
    vce: spec.vce,
    fixedEffects: (spec.fixedEffects ?? []).map((fe) => fe.name),
  };
}

function coefficientsOf(
  built: Design,
  factored: Factored,
  estimates: readonly number[],
  variance: number[][],
  df: number,
): Coefficient[] {
  const all = built.names.map((name, column): Coefficient => {
    const intercept = built.constant && column === 0;
    const at = factored.kept.indexOf(column);
    if (at === -1)
      return {
        name,
        intercept,
        estimate: Number.NaN,
        se: Number.NaN,
        t: Number.NaN,
        p: Number.NaN,
        omitted: true,
      };
    const estimate = estimates[at] ?? Number.NaN;
    const se = Math.sqrt(variance[at]?.[at] ?? Number.NaN);
    const t = estimate / se;
    return { name, intercept, estimate, se, t, p: twoTailedT(t, df), omitted: false };
  });
  // The constant is reported last, as Stata and every journal table have it.
  return [...all.filter((c) => !c.intercept), ...all.filter((c) => c.intercept)];
}

/** R² (centred where the model has a constant) and adjusted R². */
function goodness(
  spec: OlsSpec,
  rows: readonly number[],
  residuals: Column,
  centred: boolean,
  n: number,
  k: number,
) {
  const y = rows.map((row) => spec.y[row] ?? 0);
  const centre = centred ? mean(y) : 0;
  const total = y.reduce((sum, value) => sum + (value - centre) ** 2, 0);
  const r2 = total > 0 ? 1 - dot(residuals, residuals) / total : Number.NaN;
  const adjR2 = 1 - ((1 - r2) * (n - (centred ? 1 : 0))) / (n - k);
  return { r2, adjR2 };
}
