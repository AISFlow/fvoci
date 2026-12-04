/**
 * What tells two sections apart, and what pairs them: a note whose title
 * is on the line after its number keeps that title (its heading written
 * anew, its signals, a search), a table whose cells moved has changed
 * though its words did not, and a 10-K's items are paired by their number
 * alone, never by a text they share.
 */
import { describe, expect, it } from 'vitest';

import {
  compareFilings,
  shows,
  type Comparison,
} from '../../../src/lib/features/filing-compare/compare/compare.ts';
import { redline } from '../../../src/lib/features/filing-compare/compare/redline.ts';

const both = (prior: string, current: string): Comparison =>
  compareFilings(
    { period: 'FY 2025', source: 'a', text: prior },
    { period: 'FY 2026', source: 'b', text: current },
  );

describe('a note whose title is on the line after its number', () => {
  it('says its heading changed, from title to title', () => {
    const comparison = both(
      'Note 11\nContingencies\nWe have one claim.\n\nNote 12\nDebt\nWe owe $5m.',
      'Note 11\nCommitments and Contingencies\nWe have one claim.\n\nNote 12\nDebt\nWe owe $5m.',
    );
    expect(comparison.pairs.map((pair) => [pair.status, pair.renamed])).toEqual([
      [
        'modified',
        { from: 'Note 11 — Contingencies', to: 'Note 11 — Commitments and Contingencies' },
      ],
      ['unchanged', undefined],
    ]);
    expect(comparison.pairs[0]?.risks).toEqual(['contingency']);
    expect(comparison.pairs.filter((pair) => shows(pair, 'all', 'Contingencies'))).toHaveLength(1);
  });

  it('carries the signals its title names', () => {
    for (const [notes, related] of [
      [
        'Note 1\nLeases\nWe lease our offices.\n\nNote 2\nDebt\nWe owe $5m.',
        'Note 3\nRelated Party Transactions\nSales to parent were $5 million.',
      ],
      [
        '주석 1\n리스\n사무실을 리스합니다.\n\n주석 2\n차입금\n차입금은 없습니다.',
        '주석 3\n특수관계자 거래\n예시홀딩스 매출 100억원.',
      ],
    ] as const) {
      const comparison = both(notes, `${notes}\n\n${related}`);
      expect(comparison.pairs.map((pair) => [pair.status, pair.risks])).toEqual([
        ['unchanged', []],
        ['unchanged', []],
        ['added', ['related-party']],
      ]);
      expect(comparison.radar['related-party']).toBe(1);
    }
  });
});

describe('a table whose cells moved', () => {
  const head = 'Note 1 — Revenue\n구분\t당기\t전기\n';
  const tail = '\n\nNote 2 — Leases\nWe lease our offices.';

  it('has changed though its words did not', () => {
    const comparison = both(`${head}Revenue\t100\t90${tail}`, `${head}Revenue\t\t100\t90${tail}`);
    expect(comparison.pairs.map((pair) => pair.status)).toEqual(['modified', 'unchanged']);
    // Its row taken out and written anew, its cells apart: what a report writes of it.
    expect(comparison.pairs[0]?.changes).toEqual({
      removed: ['Revenue | 100 | 90'],
      added: ['Revenue | | 100 | 90'],
    });
    const { pieces } = redline(
      '구분\t당기\t전기\nRevenue\t100\t90',
      '구분\t당기\t전기\nRevenue\t\t100\t90',
      'word',
    );
    expect(
      pieces.filter((piece) => piece.step !== 'same').map((piece) => [piece.step, piece.text]),
    ).toEqual([
      ['removed', '\t'],
      ['added', '\t\t'],
    ]);
  });

  it('is unchanged when only the spaces in its cells changed', () => {
    const comparison = both(
      `${head}Revenue  from sales\t100\t90${tail}`,
      `${head}Revenue from sales \t 100\t90${tail}`,
    );
    expect(comparison.pairs.map((pair) => pair.status)).toEqual(['unchanged', 'unchanged']);
  });
});

describe("a 10-K's items", () => {
  const business =
    'Item 1. Business\nWe make parts for airlines and their suppliers around the world.';
  const market =
    'Item 5. Market for Common Equity\nOur shares trade on the New York Stock Exchange.';

  it('are never paired across their numbers by a text they share', () => {
    const boilerplate =
      'Not applicable. The information this item asks for does not apply to the company.';
    const comparison = both(
      `${business}\n\nItem 4. Mine Safety Disclosures\n${boilerplate}\n\n${market}`,
      `${business}\n\nItem 1B. Unresolved Staff Comments\n${boilerplate}\n\n${market}`,
    );
    expect(comparison.pairs.map((pair) => [pair.status, pair.shift, pair.renamed])).toEqual([
      ['unchanged', undefined, undefined],
      ['added', undefined, undefined],
      ['removed', undefined, undefined],
      ['unchanged', undefined, undefined],
    ]);
  });

  it('are never paired across their numbers by a title and a text alike', () => {
    const proxy = (year: string) =>
      `The information this item asks for is incorporated by reference to our proxy statement for the ${year} annual meeting of stockholders.`;
    const comparison = both(
      `${business}\n\nItem 10. Executive Officers and Directors\n${proxy('2025')}\n\n${market}`,
      `${business}\n\nItem 11. Executive Compensation and Directors\n${proxy('2026')}\n\n${market}`,
    );
    expect(comparison.pairs.map((pair) => [pair.status, pair.shift])).toEqual([
      ['unchanged', undefined],
      ['added', undefined],
      ['removed', undefined],
      ['unchanged', undefined],
    ]);
  });
});
