/**
 * The amounts of a filing's tables and how the two years' figures compare:
 * a small amount (0 to 99) is an amount, and only a list of numbers is the
 * notes a cell refers to; a negative in parentheses keeps its percent or
 * unit, and parentheses left open are no amount; a table's column of notes
 * is skipped and its current year's column read by its header, a year there
 * being an amount; amounts in other units (a cell's own `억원`, a section's
 * `(단위: 천원)` one year and `(단위: 백만원)` the next) are compared in the
 * current year's unit; a percentage is compared only with a percentage, its
 * change written in points.
 */
import { describe, expect, it } from 'vitest';

import { amountOf } from '../../../src/lib/features/filing-compare/compare/amounts.ts';
import {
  amountText,
  changeText,
  figureChanges,
  figuresOf,
  unitsText,
  type FigureChange,
} from '../../../src/lib/features/filing-compare/compare/figures.ts';
import { unitRatio } from '../../../src/lib/features/filing-compare/compare/units.ts';
import { cleanText } from '../../../src/lib/features/filing-compare/parse/clean.ts';
import { markupText } from '../../../src/lib/features/filing-compare/parse/markup.ts';

/** The only figure two years' texts give. */
function only(prior: string, current: string): FigureChange {
  const figures = figureChanges(prior, current);
  expect(figures).toHaveLength(1);
  const [figure] = figures;
  if (!figure) throw new Error('no figure');
  return figure;
}

describe('an amount', () => {
  it('may be small, and only a list of numbers is the notes a cell refers to', () => {
    for (const value of [0, 5, 42, 85, 99]) {
      expect(amountOf(String(value))).toMatchObject({ value, decimals: 0, percent: false });
    }
    expect(amountOf('1,234')).toMatchObject({ value: 1234 });
    expect(amountOf('5, 14')).toBeUndefined();
    expect(amountOf('3,12')).toBeUndefined();
  });

  it('in parentheses is a negative, its percent or unit inside or after them, and they must close', () => {
    expect(amountOf('(12.5%)')).toEqual({ value: -12.5, decimals: 1, percent: true, suffix: '%' });
    expect(amountOf('(1,234원)')).toEqual({
      value: -1234,
      decimals: 0,
      percent: false,
      suffix: '원',
    });
    expect(amountOf('(1,234)백만원')).toMatchObject({ value: -1234, suffix: '백만원' });
    expect(amountOf('$ (1,284.6)')).toMatchObject({ value: -1284.6, decimals: 1 });
    expect(amountOf('△300')).toMatchObject({ value: -300 });
    expect(amountOf('(-1,234)')).toMatchObject({ value: -1234 });
    expect(amountOf('(△1,234)')).toMatchObject({ value: -1234 });
    expect(amountOf('-$1,000')).toMatchObject({ value: -1000 });
    for (const cell of ['(1,234', '1,234)', '((1,234))', '(1,234))', '()', '(%)']) {
      expect(amountOf(cell), cell).toBeUndefined();
    }
  });

  it('that is a year is one only in a column of amounts', () => {
    expect(amountOf('2026')).toBeUndefined();
    expect(amountOf('2026', true)).toMatchObject({ value: 2026 });
  });
});

describe('the figures of a section', () => {
  it("read a year's small amount from its own column, never the other year's", () => {
    const provision = only('충당부채\t120\t100', '충당부채\t85\t120');
    expect(provision).toMatchObject({ prior: { value: 120 }, current: { value: 85 }, change: -35 });
    expect(provision.percent).toBeCloseTo(-29.17, 2);
    expect(only('현금\t150\t100', '현금\t0\t150')).toMatchObject({
      current: { value: 0 },
      change: -150,
      percent: -100,
    });
  });

  it("skip a table's column of notes, and read the current year's column by its header", () => {
    const head = '구분\t주석\t당기\t전기';
    const cash = only(`${head}\n현금\t5\t2024\t1,000`, `${head}\n현금\t5\t2,100\t2024`);
    expect(cash).toMatchObject({ prior: { value: 2024 }, current: { value: 2100 }, change: 76 });
    const later = only(
      '구분\t전기\t당기\n매출\t900\t1,000',
      '구분\t전기\t당기\n매출\t1,000\t1,500',
    );
    expect(later).toMatchObject({ prior: { value: 1000 }, current: { value: 1500 } });
    const years = only(
      'Segment\tFY 2024\tFY 2025\nCloud\t70\t90',
      'Segment\tFY 2025\tFY 2026\nCloud\t90\t120',
    );
    expect(years).toMatchObject({ prior: { value: 90 }, current: { value: 120 }, change: 30 });
  });

  it("compare amounts written in other units in the current year's unit", () => {
    const sales = only('매출액: 500억원', '매출액: 60,000백만원');
    expect(sales).toMatchObject({ change: 10_000, percent: 20 });
    expect(changeText(sales, 'pp')).toBe('+10,000백만원');
    const prior = '(단위: 천원)\n매출액\t120,000';
    const current = '(단위: 백만원)\n매출액\t150';
    expect(only(prior, current)).toMatchObject({
      change: 30,
      percent: 25,
      units: { prior: '천원', current: '백만원' },
    });
    const revenue = only('(in thousands)\nRevenue\t1,500', '(in millions)\nRevenue\t2.1');
    expect(revenue.change).toBe(0.6);
    expect(revenue.percent).toBeCloseTo(40, 6);
    expect(changeText(revenue, 'pp')).toBe('+0.6');
  });

  it("leave a year's amount out when its column's cell holds none, never reading the other year's", () => {
    const head = '구분\t당기\t전기';
    expect(only(`${head}\n현금\t900\t800`, `${head}\n현금\t\t900`)).toMatchObject({
      prior: { value: 900 },
      current: undefined,
      change: undefined,
    });
    const later = '구분\t전기\t당기';
    expect(only(`${later}\n현금\t800\t900`, `${later}\n현금\t900\t`)).toMatchObject({
      prior: { value: 900 },
      current: undefined,
      change: undefined,
    });
    expect(only(`${head}\n현금\t900\t800`, `${head}\n현금\tn/a\t900`).current).toBeUndefined();
  });

  it('read each table in the unit declared above it, not the first the section names', () => {
    const figures = figureChanges(
      '(단위: 천원)\n매출액\t120,000\n(단위: 원)\n주당배당금\t500',
      '(단위: 백만원)\n매출액\t150\n(단위: 원)\n주당배당금\t600',
    );
    expect(figures.map((figure) => [figure.label, figure.change, figure.percent])).toEqual([
      ['매출액', 30, 25],
      ['주당배당금', 100, 20],
    ]);
    expect(figures.map((figure) => unitsText(figure.units))).toEqual(['천원 → 백만원', '원']);
  });

  it('give no change between a percentage and an amount, nor between units that do not convert', () => {
    expect(only('Margin\t14.2%', 'Margin\t1,420')).toMatchObject({
      change: undefined,
      percent: undefined,
    });
    expect(only('(단위: 주)\n발행주식\t100', '(단위: 천원)\n발행주식\t200')).toMatchObject({
      change: undefined,
      percent: undefined,
    });
  });

  it('write a percentage with its sign, and its change in points', () => {
    const margin = only('Operating margin\t14.2%', 'Operating margin\t12.9%');
    expect(margin.change).toBe(-1.3);
    expect(margin.prior && amountText(margin.prior, margin.decimals)).toBe('14.2%');
    expect(margin.current && amountText(margin.current, margin.decimals)).toBe('12.9%');
    expect(changeText(margin, 'pp')).toBe('-1.3pp');
  });
});

/** The figures of a table written in HTML or XML, as a file of it is read. */
const tableFigures = (markup: string) =>
  figuresOf(cleanText(markupText(markup))).map(({ label, amount }) => [label, amount.value]);

/** `rows` as a pretty-printed HTML table: each row and cell on a line of its own. */
const prettyTable = (rows: readonly (readonly string[])[], head = 'th') =>
  [
    '<table>',
    '  <thead>',
    ...rows
      .slice(0, 1)
      .map(
        (cells) =>
          `    <tr>\n${cells.map((cell) => `      <${head}>${cell}</${head}>`).join('\n')}\n    </tr>`,
      ),
    '  </thead>',
    '  <tbody>',
    ...rows
      .slice(1)
      .map(
        (cells) =>
          `    <tr>\n${cells.map((cell) => `      <td>${cell}</td>`).join('\n')}\n    </tr>`,
      ),
    '  </tbody>',
    '</table>',
  ].join('\n');

describe('what the second round of review found', () => {
  it("reads an HTML table's header, minified or pretty-printed, before its first row", () => {
    expect(
      tableFigures(
        '<table><thead><tr><th>과목</th><th>주석</th><th>당기</th><th>전기</th></tr></thead><tbody><tr><td>현금</td><td>5</td><td>1,200</td><td>900</td></tr></tbody></table>',
      ),
    ).toEqual([['현금', 1200]]);
    expect(
      tableFigures(
        prettyTable([
          ['과목', '주석', '당기', '전기'],
          ['현금', '5', '1,200', '900'],
        ]),
      ),
    ).toEqual([['현금', 1200]]);
    expect(
      tableFigures(
        prettyTable([
          ['Segment', 'FY 2025', 'FY 2026'],
          ['Cloud', '90', '120'],
        ]),
      ),
    ).toEqual([['Cloud', 120]]);
    expect(
      tableFigures(
        prettyTable([
          ['구분', '당기', '전기'],
          ['현금', '', '900'],
        ]),
      ),
    ).toEqual([]);
  });

  it("keeps a table's columns over a row that names a category, and lets them go at a sentence or a blank line", () => {
    expect(
      only(
        '구분\t당기\t전기\n유동자산\n현금\t1,000\t900',
        '구분\t당기\t전기\n유동자산\n현금\t\t900',
      ),
    ).toMatchObject({
      prior: { value: 1000 },
      current: undefined,
      change: undefined,
    });
    expect(
      figuresOf(
        'Segment\tFY 2025\tFY 2026\nCurrent assets:\nCash\t90\t120\nⅡ. 비유동자산\nLand\t50\t70',
      ),
    ).toEqual([
      { label: 'Cash', amount: { value: 120, decimals: 0, percent: false }, unit: undefined },
      { label: 'Land', amount: { value: 70, decimals: 0, percent: false }, unit: undefined },
    ]);
    const sentence = figuresOf(
      '구분\t전기\t당기\n현금\t800\t900\n회사는 차입금을 모두 상환하였습니다.\n예금\t400\t500',
    );
    const blank = figuresOf('구분\t전기\t당기\n현금\t800\t900\n\n예금\t400\t500');
    for (const read of [sentence, blank]) {
      expect(read.map(({ label, amount }) => [label, amount.value])).toEqual([
        ['현금', 900],
        ['예금', 400],
      ]);
    }
  });

  it('never takes a row of a maturity year for a header, and reads a second row of a header under the first', () => {
    const bonds = figuresOf(
      '구분\t만기\t당기\t전기\n회사채 A\t2026\t50,000\t40,000\n회사채 B\t2027\tn/a\tn/a\n회사채 C\t2028\t30,000\t25,000',
    );
    expect(bonds.map(({ label, amount }) => [label, amount.value])).toEqual([
      ['회사채 A', 50000],
      ['회사채 C', 30000],
    ]);
    // Under a label spanning rows, a row starts with its column empty: its year is still the row's.
    expect(
      tableFigures(
        '<table><tr><th>구분</th><th>만기</th><th>2026년</th><th>2025년</th></tr>' +
          '<tr><td rowspan="2">회사채</td><td>2026</td><td>50,000</td><td>40,000</td></tr>' +
          '<tr><td>2027</td><td>n/a</td><td>n/a</td></tr>' +
          '<tr><td>차입금</td><td>2028</td><td>30,000</td><td>25,000</td></tr></table>',
      ),
    ).toEqual([
      ['회사채', 50000],
      ['차입금', 30000],
    ]);
    const twoRows = figuresOf(
      '과목\t주석\t제57기말\t제56기말\n\t\t2026.12.31\t2025.12.31\n현금및현금성자산\t5\t1,200\t900',
    );
    expect(twoRows.map(({ label, amount }) => [label, amount.value])).toEqual([
      ['현금및현금성자산', 1200],
    ]);
    // As HTML writes it: the first two headers span both rows, so the second row has two cells.
    expect(
      tableFigures(
        '<table><tr><th rowspan="2">과목</th><th rowspan="2">주석</th><th>제57기말</th><th>제56기말</th></tr>' +
          '<tr><th>2026.12.31</th><th>2025.12.31</th></tr>' +
          '<tr><td>현금및현금성자산</td><td>5</td><td>1,200</td><td>900</td></tr></table>',
      ),
    ).toEqual([['현금및현금성자산', 1200]]);
  });

  it('reads a header spanning a currency cell and its amount, on rows with the currency or without', () => {
    const row = (label: string, cells: readonly string[]) =>
      `<tr><td>${label}</td>${cells.map((cell) => `<td>${cell}</td>`).join('')}</tr>`;
    const spanned = (first: string, second: string, rows: readonly string[]) =>
      `<table><tr><th>Segment</th><th colspan="2">${first}</th><th colspan="2">${second}</th></tr>${rows.join('')}</table>`;
    const latestFirst = spanned('FY 2026', 'FY 2025', [
      row('Cloud', ['$', '100', '$', '90']),
      row('Services', ['', '50', '', '40']),
      row('Devices', ['', '', '$', '9']),
      row('Total', ['$', '150', '$', '139']),
    ]);
    const latestLast = spanned('FY 2025', 'FY 2026', [
      row('Cloud', ['$', '90', '$', '100']),
      row('Services', ['', '40', '', '50']),
      row('Devices', ['$', '9', '', '']),
      row('Total', ['$', '139', '$', '150']),
    ]);
    for (const table of [latestFirst, latestLast]) {
      // A year's cells left empty are no amount, never the other year's.
      expect(tableFigures(table)).toEqual([
        ['Cloud', 100],
        ['Services', 50],
        ['Total', 150],
      ]);
    }
    // EDGAR's negative, its parenthesis closed in a cell of its own.
    expect(
      tableFigures(spanned('FY 2026', 'FY 2025', [row('Loss', ['$', '(12', ')', '9'])])),
    ).toEqual([['Loss', -12]]);
  });

  it('reads a row set in with a tab before its label from its label, in either order of the years', () => {
    expect(
      figuresOf('구분\t전기\t당기\n\t현금\t90\t100').map(({ amount }) => amount.value),
    ).toEqual([100]);
    expect(
      figuresOf('구분\t당기\t전기\n\t현금\t100\t90').map(({ amount }) => amount.value),
    ).toEqual([100]);
  });

  it('takes no row labelled by a year for a second row of its header', () => {
    const years = figuresOf('구분\t2025\t2026\n2029년\tn/a\tn/a\n2030년\t50\t70');
    expect(years.map(({ label, amount }) => [label, amount.value])).toEqual([['2030년', 70]]);
  });

  it('keeps the columns over a category spanning the row in HTML', () => {
    const table = (cash: string) =>
      '<table><tr><th>구분</th><th>주석</th><th>당기</th><th>전기</th></tr>' +
      '<tr><td colspan="4">유동자산</td></tr>' +
      `<tr><td>현금</td><td>5</td>${cash}</tr></table>`;
    expect(tableFigures(table('<td>1,200</td><td>900</td>'))).toEqual([['현금', 1200]]);
    expect(tableFigures(table('<td></td><td>900</td>'))).toEqual([]);
  });

  it("reads a table's first header with one column named, which no year's row is", () => {
    expect(figuresOf('자산\t주석\t잔액\n현금\t5\t1,200').map(({ amount }) => amount.value)).toEqual(
      [1200],
    );
    expect(
      figuresOf('Type\tNote\tBalance\nCash\t5\t1,200').map(({ amount }) => amount.value),
    ).toEqual([1200]);
  });

  it('reads the rows under a label spanning rows in their columns', () => {
    expect(
      tableFigures(
        '<table><tr><th>구분</th><th>항목</th><th>당기</th><th>전기</th></tr>' +
          '<tr><td rowspan="2">자산</td><td>현금</td><td>100</td><td>90</td></tr>' +
          '<tr><td>예금</td><td>50</td><td>40</td></tr></table>',
      ),
    ).toEqual([
      ['자산', 100],
      ['예금', 50],
    ]);
    // A label set in with a tab in its cell is still the row's first cell.
    expect(
      tableFigures(
        '<w:tbl><w:tr><w:tc><w:p><w:r><w:t>구분</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>당기</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>전기</w:t></w:r></w:p></w:tc></w:tr>' +
          '<w:tr><w:tc><w:p><w:r><w:tab/><w:t>현금</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>100</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>90</w:t></w:r></w:p></w:tc></w:tr></w:tbl>',
      ),
    ).toEqual([['현금', 100]]);
  });

  it("compares an amount per share as written, never in the table's thousands or millions", () => {
    const [eps, revenue] = figureChanges(
      '(in millions, except per share data)\nBasic earnings per share\t2.50\nRevenue\t2,000',
      '(in thousands, except per share data)\nBasic earnings per share\t2.60\nRevenue\t2,100,000',
    );
    expect(eps?.change).toBe(0.1);
    expect(eps?.percent).toBeCloseTo(4, 6);
    expect(eps && unitsText(eps.units)).toBeUndefined();
    // The rest of the table is still read in its scale.
    expect(revenue).toMatchObject({ change: 100_000, percent: 5 });
    const korean = figureChanges(
      '(단위: 백만원)\n주당순이익\t1,000',
      '(단위: 천원)\n주당순이익\t1,100',
    );
    expect(korean.map((figure) => [figure.change, figure.percent])).toEqual([[100, 10]]);
  });
});

describe('units of shares and of currencies', () => {
  it('never convert a count of shares into money, nor one currency into another', () => {
    expect(unitRatio('in thousands of shares', 'in millions')).toBeUndefined();
    expect(unitRatio('in millions of USD', 'in thousands of EUR')).toBeUndefined();
    expect(unitRatio('in thousands of shares', 'in millions of shares')).toBe(0.001);
    expect(unitRatio('in millions of U.S. dollars', 'in thousands of USD')).toBe(1000);
    expect(unitRatio('in millions', 'in thousands of USD')).toBe(1000);
    expect(
      unitRatio('in millions of Canadian dollars', 'in thousands of U.S. dollars'),
    ).toBeUndefined();
    expect(unitRatio('in millions of Canadian dollars', 'in thousands of CAD')).toBe(1000);
  });
});
