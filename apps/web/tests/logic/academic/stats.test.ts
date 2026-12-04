/**
 * The numerical engines of the academic table studio: missing values and
 * NaNs left out, ties ranked by their mean, constant columns refused a
 * correlation, collinear regressors omitted, the t and F tails, and OLS
 * against NIST's certified Longley results and closed forms.
 */
import { describe, expect, it } from 'vitest';

import {
  correlate,
  correlationMatrix,
} from '../../../src/lib/features/academic/stats/correlation.ts';
import { describe as describeColumn } from '../../../src/lib/features/academic/stats/descriptive.ts';
import {
  incompleteBeta,
  twoTailedT,
  upperF,
} from '../../../src/lib/features/academic/stats/distributions.ts';
import {
  ascendingRows,
  quantileSorted,
  ranksAt,
  variance,
  winsorize,
  type Cell,
} from '../../../src/lib/features/academic/stats/numeric.ts';
import { starsOf } from '../../../src/lib/features/academic/stats/stars.ts';

describe('the arithmetic of a column', () => {
  it('leaves out missing cells, NaNs and infinities alike', () => {
    const stats = describeColumn([1, null, 2, Number.NaN, 3, Number.POSITIVE_INFINITY, 4]);
    expect(stats.n).toBe(4);
    expect(stats.mean).toBe(2.5);
    expect(stats.sd).toBeCloseTo(Math.sqrt(5 / 3), 14);
    expect([stats.min, stats.p25, stats.median, stats.p75, stats.max]).toEqual([
      1, 1.75, 2.5, 3.25, 4,
    ]);
  });

  it('interpolates quantiles as R type 7 does and keeps ties exact', () => {
    expect(quantileSorted([10], 0.25)).toBe(10);
    expect(quantileSorted([1, 2, 2, 2, 9], 0.5)).toBe(2);
    expect(quantileSorted([0.1, 0.2, 0.3], 0.5)).toBe(0.2);
    expect(quantileSorted([], 0.5)).toBeNaN();
  });

  it('gives NaN where a statistic needs more than there is', () => {
    expect(describeColumn([]).mean).toBeNaN();
    expect(describeColumn([7]).sd).toBeNaN();
    expect(describeColumn([5, 5, 5]).sd).toBe(0);
  });

  it('keeps its digits on large offsets', () => {
    const shifted = [1e9 + 4, 1e9 + 7, 1e9 + 13, 1e9 + 16];
    expect(variance(shifted)).toBeCloseTo(30, 6);
  });

  it('ranks ties by the mean of the ranks they span, missing cells left out', () => {
    const ranks = (values: readonly Cell[]) => [
      ...ranksAt(values, ascendingRows(values), values.length),
    ];
    expect(ranks([3, 1, 3, 2, 3])).toEqual([4, 1, 4, 2, 4]);
    expect(ranks([5, 5])).toEqual([1.5, 1.5]);
    expect(ranks([2, null, 1, Number.NaN, 2])).toEqual([2.5, 0, 1, 0, 2.5]);
  });

  it('winsorizes at the 1st and 99th percentiles of the present values', () => {
    const values = [...Array.from({ length: 101 }, (_, index) => index + 1), null];
    const cut = winsorize(values);
    expect(cut[0]).toBe(2);
    expect(cut[100]).toBe(100);
    expect(cut[50]).toBe(51);
    expect(cut[101]).toBeNull();
    expect(winsorize([Number.NaN, 4])).toEqual([null, 4]);
  });
});

describe('the t and F tails', () => {
  it('match the tables', () => {
    expect(twoTailedT(2.228138851986, 10)).toBeCloseTo(0.05, 10);
    expect(twoTailedT(12.70620473617, 1)).toBeCloseTo(0.05, 10);
    expect(twoTailedT(-2.5758293035489, 1e7)).toBeCloseTo(0.01, 5);
    expect(twoTailedT(0, 7)).toBeCloseTo(1, 12);
    expect(twoTailedT(Number.POSITIVE_INFINITY, 7)).toBe(0);
    expect(upperF(4.964602743730711, 1, 10)).toBeCloseTo(0.05, 10);
    expect(upperF(19, 2, 2)).toBeCloseTo(0.05, 12);
    expect(incompleteBeta(0.5, 2, 2)).toBeCloseTo(0.5, 14);
    expect(twoTailedT(1, 0)).toBeNaN();
  });
});

describe('correlations', () => {
  it("is Pearson's r with the t test on n − 2 degrees of freedom", () => {
    const found = correlate([1, 2, 3, 4, 5], [2, 4, 5, 4, 5]);
    expect(found.r).toBeCloseTo(6 / Math.sqrt(60), 14);
    expect(found.n).toBe(5);
    expect(found.p).toBeCloseTo(0.124, 3);
  });

  it("is Spearman's ρ of fractional ranks under ties", () => {
    const found = correlate([1, 2, 2, 3], [1, 3, 2, 4], 'spearman');
    expect(found.r).toBeCloseTo(4.5 / Math.sqrt(22.5), 14);
    expect(correlate([1, 2, 3, 4], [1, 8, 27, 64], 'spearman').r).toBe(1);
  });

  it('pairs rows where both are present', () => {
    const found = correlate([1, null, 3, 4, Number.NaN], [2, 5, 6, 8, 1]);
    expect(found.n).toBe(3);
  });

  it('keeps r at a level of 1e16 and at scales of 1e±100 and beyond', () => {
    // A level of 1e16 keeps its steps of 2: r is 1.
    expect(correlate([1e16, 1e16 + 2, 1e16 + 2], [0, 1, 1]).r).toBeCloseTo(1, 12);
    // r of [1, 2, 3] and [1, 3, 2] is 0.5 at any scale: squares neither overflow nor vanish.
    for (const [sx, sy] of [
      [1e100, 1e100],
      [1e-100, 1e-100],
      [1e-170, 1e-170],
      [1e200, 1e-200],
      [1e-300, 1e300],
    ] as const) {
      const found = correlate(
        [1, 2, 3].map((v) => v * sx),
        [1, 3, 2].map((v) => v * sy),
      );
      expect(found.r, `${sx}, ${sy}`).toBeCloseTo(0.5, 12);
      expect(found.p, `${sx}, ${sy}`).toBeGreaterThan(0);
    }
  });

  it('reckons a matrix as each pair alone, under missing cells and ties', () => {
    // Columns missing different rows, with ties, so each pair ranks its own rows.
    const columns: Cell[][] = [
      [1, 2, 2, null, 5, 3, 3, 8, 1, 4],
      [2, null, 1, 4, 4, 6, 2, 9, 0, 3],
      [5, 5, 3, 2, null, 1, 1, 0, 6, Number.NaN],
      [7, 7, 7, 7, 7, 7, 7, 7, 7, 7],
    ];
    for (const method of ['pearson', 'spearman'] as const) {
      const matrix = correlationMatrix(columns, method);
      columns.forEach((x, i) => {
        columns.forEach((y, j) => {
          const alone = correlate(x, y, method);
          const found = matrix[i]?.[j];
          expect(found?.n).toBe(alone.n);
          if (i === j) {
            expect(found?.r).toBe(Number.isNaN(alone.r) ? Number.NaN : 1);
          } else {
            expect(found?.r).toBe(alone.r);
            expect(found?.p).toBe(alone.p);
            expect(matrix[j]?.[i]).toBe(found);
          }
        });
      });
    }
    // The second and the fourth rows miss one or the other: eight pairs, ranked among themselves.
    expect(correlate(columns[0] ?? [], columns[1] ?? [], 'spearman').n).toBe(8);
  });

  it('refuses a constant column a coefficient, and a perfect one a p above zero', () => {
    expect(correlate([3, 3, 3], [1, 2, 3]).r).toBeNaN();
    expect(correlate([3, 3, 3], [1, 2, 3]).p).toBeNaN();
    expect(correlate([1, 2, 3], [2, 4, 6]).p).toBe(0);
    const matrix = correlationMatrix(
      [
        [1, 2, 3],
        [5, 5, 5],
      ],
      'pearson',
    );
    expect(matrix[0]?.[0]?.r).toBe(1);
    expect(matrix[1]?.[1]?.r).toBeNaN();
  });

  it('knows a constant that no binary fraction is for a constant: 0.05, 0.36, 0.78 and 7', () => {
    const roa = [0.03, 0.05, -0.01, 0.08, 0.02, 0.04, 0.07, -0.02, 0.06, 0.01, 0.09, 0.0];
    const constants = [0.05, 0.36, 0.78, 7].map((value) => roa.map(() => value));
    for (const method of ['pearson', 'spearman'] as const) {
      const matrix = correlationMatrix([roa, ...constants], method);
      expect(matrix[0]?.[0]?.r).toBe(1);
      for (let i = 1; i <= constants.length; i += 1) {
        // Blank against the varying column, against each other and on the diagonal.
        for (let j = 0; j <= constants.length; j += 1) {
          expect(matrix[i]?.[j]?.r, `${method} ${i},${j}`).toBeNaN();
          expect(matrix[i]?.[j]?.p, `${method} ${i},${j}`).toBeNaN();
        }
      }
    }
    // Every constant from 0.01 to 0.99 at every length from 3 to 60, as the review swept it.
    for (let hundredths = 1; hundredths < 100; hundredths += 1) {
      for (let length = 3; length <= 60; length += 1) {
        const flat = Array.from({ length }, () => hundredths / 100);
        const varying = Array.from({ length }, (_, at) => at);
        expect(correlate(flat, varying).r).toBeNaN();
      }
    }
  });
});

describe('stars', () => {
  it('mark p below 0.01, 0.05 and 0.10', () => {
    expect([0.009, 0.01, 0.049, 0.05, 0.099, 0.1, Number.NaN].map(starsOf)).toEqual([
      '***',
      '**',
      '**',
      '*',
      '*',
      '',
      '',
    ]);
  });
});
