/**
 * Data read in the browser and the tables built from it: delimited text
 * (quotes, line breaks, a byte-order mark, the delimiter guessed), numeric
 * columns told from text ones, missing codes, winsorizing, the codebook's
 * labels, and the three statistical tables.
 */
import { describe, expect, it } from 'vitest';

import {
  codebookTable,
  labelOf,
  mergeCodebook,
} from '../../../src/lib/features/academic/data/codebook.ts';
import {
  datasetOf,
  numericNames,
  readNumber,
  winsorized,
} from '../../../src/lib/features/academic/data/dataset.ts';
import {
  detectDelimiter,
  parseDelimited,
} from '../../../src/lib/features/academic/data/delimited.ts';
import { count, fixed } from '../../../src/lib/features/academic/table/format.ts';
import { plain } from '../../../src/lib/features/academic/table/model.ts';
import {
  fitModel,
  regressionTable,
  type ModelSpec,
  type RegressionWords,
} from '../../../src/lib/features/academic/table/regression-table.ts';
import {
  correlateVariables,
  correlationTable,
  describeVariables,
  descriptiveTable,
} from '../../../src/lib/features/academic/table/summary-tables.ts';

const CSV =
  '\uFEFFfirm,year,industry,roa,size,lev\r\n' +
  [
    ['A', 2020, 'Mfg', 0.05, 10.1, 0.4],
    ['A', 2021, 'Mfg', 0.07, 10.3, 0.42],
    ['B', 2020, 'Svc', -0.02, 9.2, 0.6],
    ['B', 2021, 'Svc', 0.01, 9.4, 0.55],
    ['C', 2020, 'Mfg', 0.09, 11.0, 0.3],
    ['C', 2021, 'Mfg', 0.11, 11.2, 0.28],
    ['D', 2020, 'Svc', 0.0, 9.8, 'NA'],
    ['D', 2021, 'Svc', 0.03, 10.0, 0.5],
  ]
    .map((row) => row.join(','))
    .join('\r\n');

const parsed = (text: string) => {
  const result = parseDelimited(text);
  if (!result.ok) throw new Error(result.problem);
  return result;
};

describe('delimited text', () => {
  it('guesses the delimiter from the first line, outside quotes', () => {
    expect(detectDelimiter('a\tb\tc\n1,2\t3')).toBe('\t');
    expect(detectDelimiter('"a;b",c,d\n')).toBe(',');
    expect(detectDelimiter('a;b;c')).toBe(';');
  });

  it('reads quotes, doubled quotes, line breaks in quotes, and pads short rows', () => {
    const result = parsed('name,note\n"Kim, C.","said ""hi""\nthen left"\nLee\n');
    expect(result.header).toEqual(['name', 'note']);
    expect(result.rows).toEqual([
      ['Kim, C.', 'said "hi"\nthen left'],
      ['Lee', ''],
    ]);
  });

  it('names blank and repeated headers, and refuses an empty text', () => {
    expect(parsed(',x,x\n1,2,3').header).toEqual(['V1', 'x', 'x_2']);
    expect(parseDelimited('only,a,header')).toEqual({ ok: false, problem: 'empty' });
  });
});

describe('the dataset', () => {
  const dataset = datasetOf(parsed(CSV));

  it('tells numeric columns from text ones, missing codes aside', () => {
    expect(numericNames(dataset)).toEqual(['year', 'roa', 'size', 'lev']);
    expect(dataset.columns.find((column) => column.name === 'lev')?.values[6]).toBeNull();
  });

  it('reads separators, accounting negatives, Unicode minus and exponents', () => {
    expect(readNumber('1,234.5')).toBe(1234.5);
    expect(readNumber('(12.5)')).toBe(-12.5);
    expect(readNumber('\u22123')).toBe(-3);
    expect(readNumber('1e-3')).toBe(0.001);
    expect(readNumber('1,23')).toBeNull();
    expect(readNumber('#N/A')).toBeNull();
    expect(readNumber('abc')).toBeNull();
  });

  it('winsorizes numeric columns only', () => {
    const cut = winsorized(dataset);
    const roa = cut.columns.find((column) => column.name === 'roa')?.values ?? [];
    expect(Math.min(...roa.filter((value): value is number => value !== null))).toBeGreaterThan(
      -0.02,
    );
    expect(cut.columns[0]?.text).toEqual(dataset.columns[0]?.text);
  });

  it('leaves an indicator as it is: a rare 1 stays a 1', () => {
    const rows = Array.from({ length: 48 }, (_, index) => `${index},${index === 7 ? 1 : 0}`);
    const cut = winsorized(datasetOf(parsed(['x,loss', ...rows].join('\n'))));
    const [x, loss] = cut.columns;
    expect(Math.max(...(loss?.values ?? []).map(Number))).toBe(1);
    expect(Math.max(...(x?.values ?? []).map(Number))).toBeLessThan(47);
  });

  it('labels variables from the codebook, unit in parentheses', () => {
    const codebook = mergeCodebook(
      [
        {
          variable: 'size',
          displayLabel: '기업규모',
          unit: 'ln 자산',
          definition: '총자산의 자연로그',
        },
      ],
      ['roa', 'size'],
    );
    expect(labelOf(codebook, 'size')).toBe('기업규모 (ln 자산)');
    expect(labelOf(codebook, 'roa')).toBe('roa');
    const table = codebookTable(codebook, {
      caption: 'Variable definitions',
      variable: 'Variable',
      label: 'Label',
      unit: 'Unit',
      definition: 'Definition',
    });
    expect(table.body[1]?.map(plain)).toEqual(['size', '기업규모', 'ln 자산', '총자산의 자연로그']);
  });
});

describe('the tables', () => {
  const dataset = datasetOf(parsed(CSV));
  const codebook = mergeCodebook([], numericNames(dataset));

  it('formats numbers as tables print them', () => {
    expect(fixed(-0.0001, 3)).toBe('0.000');
    expect(fixed(Number.NaN, 3)).toBe('');
    expect(count(1234567)).toBe('1,234,567');
  });

  it('describes each variable: N, mean, SD and the quantiles', () => {
    const described = describeVariables(dataset, ['roa', 'lev', 'firm']);
    const table = descriptiveTable(described, codebook, 3, {
      caption: 'Table 1',
      variable: 'Variable',
      statistics: ['N', 'Mean', 'SD', 'Min', 'P25', 'Median', 'P75', 'Max'],
    });
    expect(table.body).toHaveLength(2);
    // Mean 0.0425, SD √(0.0145 / 7), P25 between 0 and 0.01 at 0.75 (0.0075, a hair under in binary).
    expect(table.body[0]?.map(plain)).toEqual([
      'roa',
      '8',
      '0.043',
      '0.046',
      '-0.020',
      '0.007',
      '0.040',
      '0.075',
      '0.110',
    ]);
    expect(table.body[1]?.[1]?.text).toBe('7');
  });

  it('puts Pearson below the diagonal and Spearman above, starred', () => {
    const table = correlationTable(
      correlateVariables(dataset, ['roa', 'size', 'lev'], true),
      codebook,
      { stars: true, decimals: 2 },
      { caption: 'Table 2', variable: 'Variable', note: 'note', stars: 'stars' },
    );
    expect(table.head[0]?.map(plain)).toEqual(['Variable', '(1)', '(2)', '(3)']);
    expect(table.body[0]?.[1]?.text).toBe('1.00');
    expect(table.body[1]?.[1]?.text).toMatch(/^0\.\d\d$/);
    expect(table.body[1]?.[1]?.stars).toBe('***');
    expect(table.body[0]?.[2]?.text).not.toBe('');
    expect(table.notes).toEqual(['note', 'stars']);
  });

  it('compares models side by side with fixed effects rows and fit statistics', () => {
    const words: RegressionWords = {
      caption: 'Table 3',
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
      parenthesesNote: 't-statistics in parentheses.',
      vceNote: 'Robust.',
      starsNote: 'stars',
    };
    const models: ModelSpec[] = [
      { id: 'a', dependent: 'roa', regressors: ['size'], fixedEffects: [] },
      { id: 'b', dependent: 'roa', regressors: ['size', 'lev'], fixedEffects: ['year'] },
    ];
    const fits = models.map((model) => fitModel(dataset, model, { vce: 'hc1', intercept: true }));
    const table = regressionTable(
      models,
      fits,
      codebook,
      { show: 't', decimals: 3, stars: true },
      words,
    );
    const labels = table.body.map((row) => row[0]?.text);
    expect(labels).toEqual([
      'size',
      '',
      'lev',
      '',
      'Constant',
      '',
      'year FE',
      'N',
      'R²',
      'Adj. R²',
      'F',
    ]);
    expect(table.body[6]?.map(plain)).toEqual(['year FE', 'No', 'Yes']);
    expect(table.body[7]?.map(plain)).toEqual(['N', '8', '7']);
    expect(table.body[1]?.[1]?.text).toMatch(/^\(-?\d+\.\d{3}\)$/);
    expect(table.body[4]?.[2]?.text).toBe('');
    expect(table.head[1]?.map(plain)).toEqual(['Dependent variable', 'roa', 'roa']);
    expect(table.notes).toEqual(['t-statistics in parentheses. Robust.', 'stars']);
  });
});
