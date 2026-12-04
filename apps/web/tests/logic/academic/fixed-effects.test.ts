/**
 * Fixed effects absorbed where plain alternating projections crawl: a sparse
 * chain of two effects (level j of the first meets levels j and j + 1 of the
 * second) against the same model with a dummy for every level; a model
 * whose effects do not converge is not fitted; and a variable of large
 * level converges against its own spread.
 */
import { describe, expect, it } from 'vitest';

import { absorb, levelsOf } from '../../../src/lib/features/academic/stats/absorb.ts';
import { ols, type OlsFit, type OlsSpec } from '../../../src/lib/features/academic/stats/ols.ts';

function fitted(spec: OlsSpec): OlsFit {
  const result = ols(spec);
  if (!result.ok) throw new Error(result.problem);
  return result;
}

/** A chain of `levels` × `levels + 1` levels, two rows per edge, the effects trending along it. */
function chain(levels: number): { y: number[]; x: number[]; first: string[]; second: string[] } {
  let state = 7 + levels;
  const uniform = (): number => {
    state = (state * 1103515245 + 12345) % 2147483648;
    return (state + 0.5) / 2147483648;
  };
  const noise = (): number => uniform() + uniform() + uniform() - 1.5;
  const data = {
    y: [] as number[],
    x: [] as number[],
    first: [] as string[],
    second: [] as string[],
  };
  for (let j = 0; j < levels; j += 1) {
    for (const k of [j, j + 1]) {
      for (let copy = 0; copy < 2; copy += 1) {
        const x = j * 0.5 - k * 0.3 + noise();
        data.x.push(x);
        data.y.push(2 * x + 1.5 * j + 1.2 * k + noise() * 0.5);
        data.first.push(`a${j}`);
        data.second.push(`b${k}`);
      }
    }
  }
  return data;
}

/** One indicator per level of `values`, the first level's left out where `dropFirst`. */
function dummies(values: readonly string[], name: string, dropFirst: boolean) {
  const levels = [...new Set(values)].slice(dropFirst ? 1 : 0);
  return levels.map((level) => ({
    name: `${name}=${level}`,
    values: values.map((value) => (value === level ? 1 : 0)),
  }));
}

describe('fixed effects that meet sparsely', () => {
  it('give the slope and error of the dummies on a chain of 200 × 201 levels', () => {
    const data = chain(200);
    for (const vce of ['classical', 'hc1'] as const) {
      const absorbed = fitted({
        y: data.y,
        regressors: [{ name: 'x', values: data.x }],
        fixedEffects: [
          { name: 'first', values: data.first },
          { name: 'second', values: data.second },
        ],
        vce,
      });
      const explicit = fitted({
        y: data.y,
        regressors: [
          { name: 'x', values: data.x },
          ...dummies(data.first, 'first', false),
          ...dummies(data.second, 'second', true),
        ],
        intercept: false,
        vce,
      });
      const [slope] = absorbed.coefficients;
      const [reference] = explicit.coefficients;
      expect(slope?.estimate).toBeCloseTo(reference?.estimate ?? 0, 9);
      expect(slope?.se).toBeCloseTo(reference?.se ?? 0, 9);
      expect(absorbed.k).toBe(explicit.k);
      expect(absorbed.dfResidual).toBe(800 - 401);
    }
  });

  it('are not fitted when they do not converge, rather than fitted half-demeaned', () => {
    const data = chain(200);
    const spec: OlsSpec = {
      y: data.y,
      regressors: [{ name: 'x', values: data.x }],
      fixedEffects: [
        { name: 'first', values: data.first },
        { name: 'second', values: data.second },
      ],
      vce: 'hc1',
      maxSweeps: 3,
    };
    expect(ols(spec)).toEqual({ ok: false, problem: 'not-converged', n: 800 });
    const first = levelsOf(data.first);
    const second = levelsOf(data.second);
    expect(absorb(Float64Array.from(data.x), [first, second], 3).converged).toBe(false);
    expect(absorb(Float64Array.from(data.x), [first, second]).converged).toBe(true);
  });

  it('converge against the spread of a variable, not its level', () => {
    const effects = [levelsOf(['0', '0', '1', '1']), levelsOf(['0', '1', '0', '0'])];
    // The second effect's level of its own holds the 2: the exact answer is nothing at all.
    const offset = absorb(Float64Array.from([1e12, 1e12 + 2, 1e12, 1e12]), effects);
    expect(offset.converged).toBe(true);
    for (const value of offset.column) expect(Math.abs(value)).toBeLessThan(1e-9);
    const plain = absorb(Float64Array.from([0, 2, 0, 0]), effects);
    for (const value of plain.column) expect(Math.abs(value)).toBeLessThan(1e-12);
  });
});

describe('fixed effects that absorb every regressor', () => {
  const groups = Array.from({ length: 24 }, (_, row) => `g${String(row % 4)}`);
  /** Constant within each group, so the effects leave nothing of it. */
  const level = groups.map((group) => Number(group.slice(1)) * 2 + 1);
  const y = level.map((value, row) => Math.sin(row) + value);

  it('say the model is collinear, not that it has too few observations, where degrees remain', () => {
    expect(
      ols({
        y,
        regressors: [{ name: 'x', values: level }],
        fixedEffects: [{ name: 'g', values: groups }],
        vce: 'classical',
      }),
    ).toEqual({ ok: false, problem: 'collinear', n: 24 });
  });

  it('say the same of a variable that is nothing but zeros, through the origin', () => {
    expect(
      ols({
        y,
        regressors: [{ name: 'zero', values: y.map(() => 0) }],
        intercept: false,
        vce: 'hc1',
      }),
    ).toEqual({ ok: false, problem: 'collinear', n: 24 });
  });

  it('still say too few observations where the effects leave no degree at all', () => {
    expect(
      ols({
        y: [1, 2, 3, 4],
        regressors: [{ name: 'x', values: [1, 2, 3, 4] }],
        fixedEffects: [{ name: 'g', values: ['a', 'b', 'c', 'd'] }],
        vce: 'classical',
      }),
    ).toEqual({ ok: false, problem: 'too-few-observations', n: 4 });
  });
});
