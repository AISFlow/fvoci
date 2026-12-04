/**
 * OLS of the regression table against NIST's certified Longley results (an
 * ill-conditioned design), the closed form of HC1 in a simple regression,
 * fixed effects absorbed against the same model with dummies, the
 * collinearity guard, and listwise deletion.
 */
import { describe, expect, it } from 'vitest';

import { ols, type OlsFit, type OlsSpec } from '../../../src/lib/features/academic/stats/ols.ts';
import { regressionTable } from '../../../src/lib/features/academic/table/regression-table.ts';

/** NIST StRD Longley: y, then x1 … x6. */
const LONGLEY = [
  [60323, 83.0, 234289, 2356, 1590, 107608, 1947],
  [61122, 88.5, 259426, 2325, 1456, 108632, 1948],
  [60171, 88.2, 258054, 3682, 1616, 109773, 1949],
  [61187, 89.5, 284599, 3351, 1650, 110929, 1950],
  [63221, 96.2, 328975, 2099, 3099, 112075, 1951],
  [63639, 98.1, 346999, 1932, 3594, 113270, 1952],
  [64989, 99.0, 365385, 1870, 3547, 115094, 1953],
  [63761, 100.0, 363112, 3578, 3350, 116219, 1954],
  [66019, 101.2, 397469, 2904, 3048, 117388, 1955],
  [67857, 104.6, 419180, 2822, 2857, 118734, 1956],
  [68169, 108.4, 442769, 2936, 2798, 120445, 1957],
  [66513, 110.8, 444546, 4681, 2637, 121950, 1958],
  [68655, 112.6, 482704, 3813, 2552, 123366, 1959],
  [69564, 114.2, 502601, 3931, 2514, 125368, 1960],
  [69331, 115.7, 518173, 4806, 2572, 127852, 1961],
  [70551, 116.9, 554894, 4007, 2827, 130081, 1962],
];

const column = (index: number): number[] => LONGLEY.map((row) => row[index] ?? 0);

function fitted(spec: OlsSpec): OlsFit {
  const result = ols(spec);
  if (!result.ok) throw new Error(result.problem);
  return result;
}

const relative = (actual: number, expected: number): number =>
  Math.abs(actual - expected) / Math.abs(expected);

describe('OLS', () => {
  it("matches NIST's certified Longley coefficients, errors, R² and F", () => {
    const fit = fitted({
      y: column(0),
      regressors: [1, 2, 3, 4, 5, 6].map((index) => ({ name: `x${index}`, values: column(index) })),
      vce: 'classical',
    });
    const certified = [
      [15.0618722713733, 84.9149257747669],
      [-0.035819179292591, 0.0334910077722432],
      [-2.02022980381683, 0.488399681651699],
      [-1.03322686717359, 0.214274163161675],
      [-0.0511041056535807, 0.22607320006937],
      [1829.15146461355, 455.478499142212],
      [-3482258.63459582, 890420.383607373],
    ];
    expect(fit.coefficients.map((c) => c.name)).toEqual([
      'x1',
      'x2',
      'x3',
      'x4',
      'x5',
      'x6',
      '_cons',
    ]);
    fit.coefficients.forEach((coefficient, index) => {
      const [estimate = 0, se = 0] = certified[index] ?? [];
      expect(relative(coefficient.estimate, estimate)).toBeLessThan(1e-7);
      expect(relative(coefficient.se, se)).toBeLessThan(1e-7);
    });
    expect(relative(fit.r2, 0.995479004577296)).toBeLessThan(1e-10);
    expect(relative(fit.f, 330.285339234588)).toBeLessThan(1e-7);
    expect(fit.fDf).toEqual([6, 9]);
    expect(fit.n).toBe(16);
    expect(fit.adjR2).toBeCloseTo(1 - ((1 - fit.r2) * 15) / 9, 12);
  });

  it('gives the closed form of HC1 in a simple regression', () => {
    const x = [1, 2, 3, 4, 5, 6, 7, 8];
    const y = [1.2, 1.9, 3.4, 3.9, 5.8, 5.6, 7.9, 7.1];
    const fit = fitted({ y, regressors: [{ name: 'x', values: x }], vce: 'hc1' });
    const n = x.length;
    const mx = x.reduce((a, b) => a + b, 0) / n;
    const my = y.reduce((a, b) => a + b, 0) / n;
    const sxx = x.reduce((sum, value) => sum + (value - mx) ** 2, 0);
    const b1 = x.reduce((sum, value, i) => sum + (value - mx) * ((y[i] ?? 0) - my), 0) / sxx;
    const b0 = my - b1 * mx;
    const meat = x.reduce((sum, value, i) => {
      const e = (y[i] ?? 0) - b0 - b1 * value;
      return sum + (value - mx) ** 2 * e * e;
    }, 0);
    const hc1 = Math.sqrt(((n / (n - 2)) * meat) / sxx ** 2);
    expect(fit.coefficients[0]?.estimate).toBeCloseTo(b1, 12);
    expect(fit.coefficients[0]?.se).toBeCloseTo(hc1, 12);
    // With one slope, the robust Wald F is the square of its t.
    expect(fit.f).toBeCloseTo((fit.coefficients[0]?.t ?? 0) ** 2, 9);
  });

  it('absorbs fixed effects as dummies would, in errors classical and robust', () => {
    const rows = 40;
    const industry = Array.from({ length: rows }, (_, i) => ['A', 'B', 'C', 'D'][i % 4] ?? 'A');
    const year = Array.from({ length: rows }, (_, i) => String(2020 + Math.floor(i / 8)));
    const x = Array.from({ length: rows }, (_, i) => Math.sin(i * 1.7) * 3 + i / 10);
    const z = Array.from({ length: rows }, (_, i) => Math.cos(i * 0.9));
    const y = x.map((value, i) => 0.5 * value - 1.2 * (z[i] ?? 0) + (i % 4) + Math.sin(i * 7.3));
    const dummies = (levels: readonly string[], name: string) =>
      [...new Set(levels)].slice(1).map((level) => ({
        name: `${name}=${level}`,
        values: levels.map((value) => (value === level ? 1 : 0)),
      }));
    for (const vce of ['classical', 'hc1'] as const) {
      const absorbed = fitted({
        y,
        regressors: [
          { name: 'x', values: x },
          { name: 'z', values: z },
        ],
        fixedEffects: [
          { name: 'industry', values: industry },
          { name: 'year', values: year },
        ],
        vce,
      });
      const explicit = fitted({
        y,
        regressors: [
          { name: 'x', values: x },
          { name: 'z', values: z },
          ...dummies(industry, 'industry'),
          ...dummies(year, 'year'),
        ],
        vce,
      });
      expect(absorbed.coefficients.map((c) => c.name)).toEqual(['x', 'z']);
      for (const [index, coefficient] of absorbed.coefficients.entries()) {
        expect(coefficient.estimate).toBeCloseTo(explicit.coefficients[index]?.estimate ?? 0, 9);
        expect(coefficient.se).toBeCloseTo(explicit.coefficients[index]?.se ?? 0, 9);
      }
      expect(absorbed.k).toBe(explicit.k);
      expect(absorbed.r2).toBeCloseTo(explicit.r2, 10);
      expect(absorbed.adjR2).toBeCloseTo(explicit.adjR2, 10);
      expect(absorbed.fixedEffects).toEqual(['industry', 'year']);
    }
  });

  it('counts the levels of an effect once, however often it is chosen or nested', () => {
    const rows = 24;
    const firm = Array.from({ length: rows }, (_, i) => `F${i % 6}`);
    const industry = firm.map((name) => (Number(name.slice(1)) < 3 ? 'A' : 'B'));
    const year = Array.from({ length: rows }, (_, i) => String(2020 + Math.floor(i / 6)));
    const x = Array.from({ length: rows }, (_, i) => Math.sin(i * 1.3) * 2 + i / 7);
    const y = x.map((value, i) => 0.8 * value + Math.cos(i * 2.1));
    const fit = (...effects: { name: string; values: string[] }[]) =>
      fitted({ y, regressors: [{ name: 'x', values: x }], fixedEffects: effects, vce: 'hc1' });
    const byFirm = fit({ name: 'firm', values: firm });
    // The same column twice, and an industry over its firms, add nothing.
    for (const same of [
      fit({ name: 'firm', values: firm }, { name: 'again', values: firm }),
      fit({ name: 'industry', values: industry }, { name: 'firm', values: firm }),
    ]) {
      expect(same.k).toBe(byFirm.k);
      expect(same.coefficients[0]?.se).toBeCloseTo(byFirm.coefficients[0]?.se ?? 0, 9);
      expect(same.coefficients[0]?.p).toBeCloseTo(byFirm.coefficients[0]?.p ?? 0, 9);
    }
    // Firm and year connect every row: their levels less one, and the slope.
    expect(fit({ name: 'firm', values: firm }, { name: 'year', values: year }).k).toBe(
      6 + 4 - 1 + 1,
    );
  });

  it('omits a regressor the others span, and a constant one', () => {
    const x = [1, 2, 3, 4, 5, 6];
    const fit = fitted({
      y: [2, 4.1, 5.9, 8.2, 9.9, 12.1],
      regressors: [
        { name: 'x', values: x },
        { name: 'double', values: x.map((value) => value * 2) },
        { name: 'flat', values: [4, 4, 4, 4, 4, 4] },
      ],
      vce: 'classical',
    });
    expect(fit.coefficients.map((c) => [c.name, c.omitted])).toEqual([
      ['x', false],
      ['double', true],
      ['flat', true],
      ['_cons', false],
    ]);
    // A constant no binary fraction is leaves a residue of rounding about its mean: still constant.
    for (const value of [0.05, 0.36, 0.78]) {
      const constant = fitted({
        y: [2, 4.1, 5.9, 8.2, 9.9, 12.1],
        regressors: [
          { name: 'x', values: x },
          { name: 'rate', values: x.map(() => value) },
        ],
        vce: 'hc1',
      });
      expect(constant.coefficients.find((c) => c.name === 'rate')?.omitted).toBe(true);
    }
    expect(fit.coefficients[1]?.estimate).toBeNaN();
    expect(fit.k).toBe(2);
    expect(Number.isFinite(fit.coefficients[0]?.se)).toBe(true);
  });

  it('drops rows missing any variable, and refuses too few', () => {
    const fit = fitted({
      y: [1, 2, null, 4, 5, Number.NaN, 7],
      regressors: [{ name: 'x', values: [1, 2.5, 3, null, 5.5, 6, 6.5] }],
      vce: 'classical',
    });
    expect(fit.n).toBe(4);
    expect(
      ols({ y: [1, 2], regressors: [{ name: 'x', values: [1, 2] }], vce: 'classical' }),
    ).toEqual({
      ok: false,
      problem: 'too-few-observations',
      n: 2,
    });
    expect(ols({ y: [1, 2, 3], regressors: [], vce: 'hc1' })).toMatchObject({
      problem: 'no-regressors',
    });
  });

  it('fits through the origin with an uncentred R² when asked', () => {
    const fit = fitted({
      y: [2, 4, 6.1],
      regressors: [{ name: 'x', values: [1, 2, 3] }],
      intercept: false,
      vce: 'classical',
    });
    expect(fit.coefficients.map((c) => c.name)).toEqual(['x']);
    expect(fit.r2).toBeGreaterThan(0.99);
  });

  it('tells a column named _cons from the constant, with a constant and without', () => {
    const x = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
    const w = [3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8];
    const y = x.map((value, at) => 1 + 2 * value - 0.1 * (w[at] ?? 0) + (at % 3) * 0.2);
    for (const intercept of [true, false]) {
      const spec = (name: string): OlsSpec => ({
        y,
        regressors: [
          { name: 'x', values: x },
          { name, values: w },
        ],
        intercept,
        vce: 'classical',
      });
      const named = fitted(spec('_cons'));
      const other = fitted(spec('w'));
      expect(named.coefficients.map((c) => [c.name, c.intercept])).toEqual([
        ['x', false],
        ['_cons', false],
        ...(intercept ? [['_cons', true]] : []),
      ]);
      // The name changes nothing: the column keeps its own estimate, and the F counts both slopes.
      expect(named.coefficients[1]?.estimate).toBeCloseTo(other.coefficients[1]?.estimate ?? 0, 12);
      expect(named.fDf).toEqual([2, intercept ? 9 : 10]);
      expect(named.f).toBeCloseTo(other.f, 9);
      const table = regressionTable(
        [{ id: 'm', dependent: 'y', regressors: ['x', '_cons'], fixedEffects: [] }],
        [named],
        [],
        { show: 'se', decimals: 3, stars: false },
        {
          caption: 'Table 3. Regression results',
          dependent: 'Dependent variable',
          constant: 'Constant',
          fixedEffect: (label) => `${label} FE`,
          yes: 'Yes',
          no: 'No',
          observations: 'N',
          r2: 'R²',
          adjR2: 'Adj. R²',
          f: 'F',
          omitted: '(omitted)',
          parenthesesNote: '',
          vceNote: '',
          starsNote: '',
        },
      );
      const rows = table.body.map((row) => [row[0]?.text, row[1]?.text]);
      expect(rows[2]).toEqual(['_cons', (other.coefficients[1]?.estimate ?? 0).toFixed(3)]);
      expect(rows.some(([label]) => label === 'Constant')).toBe(intercept);
    }
  });
});

/** The review's degenerate data: 40 rows of y, x1, a regressor collinear with x1 to 1e-7, and one of 1e12 ± 1,000. */
function degenerate(): { y: number[]; x1: number[]; near: number[]; big: number[] } {
  let state = 99;
  const uniform = (): number => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const normal = (): number => {
    let a = 0;
    while (a === 0) a = uniform();
    return Math.sqrt(-2 * Math.log(a)) * Math.cos(2 * Math.PI * uniform());
  };
  const data = { y: [] as number[], x1: [] as number[], near: [] as number[], big: [] as number[] };
  for (let row = 0; row < 40; row += 1) {
    const x1 = Number(normal().toFixed(4));
    const x2 = Number((normal() * 2 + 1).toFixed(4));
    data.y.push(Number((1 + 2 * x1 - x2 + normal() * 0.5).toFixed(5)));
    data.big.push(1e12 + Math.round(normal() * 1000));
    normal();
    data.near.push(Number((x1 + 1e-7 * normal()).toFixed(10)));
    data.x1.push(x1);
  }
  return data;
}

describe('OLS on ill-conditioned designs, against exact rational arithmetic', () => {
  const data = degenerate();

  it('keeps the F of two near-collinear regressors to its digits', () => {
    for (const [vce, exact] of [
      ['classical', 13.493283339259],
      ['hc1', 18.097903496583392],
    ] as const) {
      const fit = fitted({
        y: data.y,
        regressors: [
          { name: 'x1', values: data.x1 },
          { name: 'near', values: data.near },
        ],
        vce,
      });
      expect(relative(fit.f, exact)).toBeLessThan(1e-8);
    }
  });

  it('keeps a regressor of large level and small spread', () => {
    const fit = fitted({
      y: data.y,
      regressors: [
        { name: 'x1', values: data.x1 },
        { name: 'big', values: data.big },
      ],
      vce: 'classical',
    });
    const big = fit.coefficients.find((c) => c.name === 'big');
    expect(big?.omitted).toBe(false);
    expect(relative(big?.estimate ?? 0, -0.00030080663)).toBeLessThan(1e-7);
    expect(relative(big?.se ?? 0, 0.00041222544)).toBeLessThan(1e-7);
    expect(relative(fit.f, 13.895519902224796)).toBeLessThan(1e-8);
  });

  it('keeps a regressor whose spread is a hundredth at a level of 1e12, as fitted at level 0', () => {
    const offsets = [0, 0.01, 0.02, 0.03, 0.04, 0.05, 0.01, 0.03];
    const y = [1.2, 2.3, 2.9, 4.1, 5.2, 5.8, 2.1, 3.9];
    const x = offsets.map((offset) => 1e12 + offset);
    const slope = (values: number[]) =>
      fitted({ y, regressors: [{ name: 'x', values }], vce: 'hc1' }).coefficients[0];
    const high = slope(x);
    // The offsets the doubles at 1e12 hold, taken from them exactly.
    const low = slope(x.map((value) => value - 1e12));
    expect(high?.omitted).toBe(false);
    expect(relative(high?.estimate ?? 0, low?.estimate ?? 0)).toBeLessThan(1e-9);
    expect(relative(high?.se ?? 0, low?.se ?? 0)).toBeLessThan(1e-9);
  });
});
