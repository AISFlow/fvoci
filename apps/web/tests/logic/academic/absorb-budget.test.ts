/**
 * What absorbing fixed effects may cost, in two places a review found it
 * unbounded:
 * - a model whose effects take every degree of freedom is refused for want of
 *   observations before any of its variables is absorbed (absorbing them is
 *   what takes the time, and its answer is of no use);
 * - the work of absorbing two or more effects (cells times sweeps) is drawn
 *   from one `Work` that the models of a study share, so that sixteen
 *   variables of eight models, each within the limit of one, are not a minute
 *   with the tab held.
 * A single effect is a pass over the rows and draws on nothing.
 */
import { describe, expect, it } from 'vitest';

import { absorb, levelsOf, type Work } from '../../../src/lib/features/academic/stats/absorb.ts';
import { ols, type OlsSpec } from '../../../src/lib/features/academic/stats/ols.ts';

const noise = (row: number, salt: number): number => Math.sin(row * 12.9898 + salt * 78.233);

/**
 * Two effects in one long chain: each row joins a level of the first to one of
 * the second (level q of both, then q + 1 of the first), so alternating
 * projections crawl along it and the sweeps are counted in hundreds. Two rows
 * to an edge, so that the effects leave degrees of freedom: the cells are the
 * edges, and the rows twice as many.
 */
function chain(edges: number, regressors = 1) {
  const first: string[] = [];
  const second: string[] = [];
  for (let edge = 0; edge < edges; edge += 1) {
    const level = Math.floor(edge / 2);
    for (let copy = 0; copy < 2; copy += 1) {
      first.push(`a${String(level + (edge % 2))}`);
      second.push(`b${String(level)}`);
    }
  }
  const rows = first.length;
  const column = (salt: number) => Array.from({ length: rows }, (_, row) => noise(row, salt));
  return {
    first,
    second,
    y: column(99),
    regressors: Array.from({ length: regressors }, (_, at) => ({
      name: `x${String(at)}`,
      values: column(at),
    })),
  };
}

const spec = (edges: number, maxSweeps?: number): OlsSpec => {
  const data = chain(edges);
  return {
    y: data.y,
    regressors: data.regressors,
    fixedEffects: [
      { name: 'first', values: data.first },
      { name: 'second', values: data.second },
    ],
    vce: 'hc1',
    ...(maxSweeps === undefined ? {} : { maxSweeps }),
  };
};

const fresh = (left: number): Work => ({ left, refused: false });

/** The cell-sweeps absorbing one variable of a chain takes, read off a budget too big to bind. */
function sweepsOf(edges: number): number {
  const data = chain(edges);
  const work = fresh(1e12);
  const done = absorb(
    Float64Array.from(data.y),
    [levelsOf(data.first), levelsOf(data.second)],
    undefined,
    work,
  );
  expect(done.converged).toBe(true);
  return 1e12 - work.left;
}

/** The cell-sweeps one whole model of a chain (its regressor and its outcome) takes. */
function spentBy(edges: number): number {
  const work = fresh(1e12);
  expect(ols({ ...spec(edges), work }).ok).toBe(true);
  return 1e12 - work.left;
}

describe('a model whose effects take every degree of freedom', () => {
  /** Every row its own level of both effects: the dummies span the rows. */
  const saturated = (rows: number): OlsSpec => ({
    y: Array.from({ length: rows }, (_, row) => noise(row, 1)),
    regressors: [{ name: 'x', values: Array.from({ length: rows }, (_, row) => noise(row, 2)) }],
    fixedEffects: [
      { name: 'first', values: Array.from({ length: rows }, (_, row) => `a${String(row)}`) },
      { name: 'second', values: Array.from({ length: rows }, (_, row) => `b${String(row)}`) },
    ],
    vce: 'classical',
  });

  it('is refused for want of observations, not after absorbing a variable that gives up first', () => {
    // One sweep is too few for any variable here: absorbed first, the model would say it did not converge.
    expect(ols({ ...saturated(40), maxSweeps: 1 })).toEqual({
      ok: false,
      problem: 'too-few-observations',
      n: 40,
    });
  });

  it('draws nothing on the work it is given', () => {
    const work = fresh(1e9);
    expect(ols({ ...saturated(40), work })).toMatchObject({ problem: 'too-few-observations' });
    expect(work).toEqual({ left: 1e9, refused: false });
  });

  it('is still refused as before with the one effect that saturates it', () => {
    const rows = 12;
    const one: OlsSpec = {
      ...saturated(rows),
      fixedEffects: [
        { name: 'first', values: Array.from({ length: rows }, (_, row) => `a${String(row)}`) },
      ],
    };
    expect(ols(one)).toMatchObject({ ok: false, problem: 'too-few-observations' });
  });
});

describe('the work of absorbing two effects', () => {
  it('is taken from what is given, and is the cells times the sweeps used', () => {
    const spent = sweepsOf(400);
    // 400 cells, and a chain of two hundred levels takes more than a few sweeps.
    expect(spent).toBeGreaterThan(400 * 10);
    expect(spent % 400).toBe(0);
  });

  it('gives a variable up, saying so, when what is left is less than it takes, and goes no further than it', () => {
    const spent = sweepsOf(400);
    const work = fresh(Math.floor(spent / 2));
    const data = chain(400);
    const done = absorb(
      Float64Array.from(data.y),
      [levelsOf(data.first), levelsOf(data.second)],
      undefined,
      work,
    );
    expect(done.converged).toBe(false);
    expect(work.refused).toBe(true);
    expect(work.left).toBeGreaterThanOrEqual(0);
  });

  it('does not begin with nothing left', () => {
    const work = fresh(0);
    const data = chain(400);
    const done = absorb(
      Float64Array.from(data.y),
      [levelsOf(data.first), levelsOf(data.second)],
      undefined,
      work,
    );
    expect(done.converged).toBe(false);
    expect(work).toEqual({ left: 0, refused: true });
  });

  it('is not refused where it is enough', () => {
    const spent = sweepsOf(400);
    const work = fresh(spent + 400);
    const data = chain(400);
    const done = absorb(
      Float64Array.from(data.y),
      [levelsOf(data.first), levelsOf(data.second)],
      undefined,
      work,
    );
    expect(done.converged).toBe(true);
    expect(work.refused).toBe(false);
    expect(work.left).toBe(400);
  });

  it('is not drawn on by a single effect, which is one pass over the rows', () => {
    const work = fresh(100);
    const data = chain(400);
    absorb(Float64Array.from(data.y), [levelsOf(data.first)], undefined, work);
    expect(work).toEqual({ left: 100, refused: false });
  });
});

describe('models that share one budget', () => {
  it('the first is fitted, and the second, which needs as much again, is refused for want of it', () => {
    const edges = 400;
    const perModel = spentBy(edges);
    const work = fresh(Math.floor(perModel * 1.5));
    const first = ols({ ...spec(edges), work });
    const second = ols({ ...spec(edges), work });
    expect(first.ok).toBe(true);
    expect(second).toMatchObject({ ok: false, problem: 'not-converged' });
    expect(work.refused).toBe(true);
    expect(work.left).toBeGreaterThanOrEqual(0);
  });

  it('are both fitted when the budget is for both', () => {
    const edges = 400;
    const work = fresh(spentBy(edges) * 2);
    expect(ols({ ...spec(edges), work }).ok).toBe(true);
    expect(ols({ ...spec(edges), work }).ok).toBe(true);
    expect(work.refused).toBe(false);
  });
});
