/**
 * How two years of a filing are compared: sections paired across the years
 * (a note renumbered, a section renamed, one added or removed), the signals
 * of risk read only from what changed, the redline by words or sentences
 * that always gives back both texts and falls back to paragraphs under its
 * budget, the folding of long shared runs, and the figures of a section
 * with their change and change in percent.
 */
import { describe, expect, it } from 'vitest';

import { alignSections } from '../../../src/lib/features/filing-compare/compare/align.ts';
import {
  amountOf,
  formatAmount,
  formatChange,
  percentChange,
} from '../../../src/lib/features/filing-compare/compare/amounts.ts';
import {
  compareFilings,
  shows,
  type Comparison,
} from '../../../src/lib/features/filing-compare/compare/compare.ts';
import { figureChanges, unitOf } from '../../../src/lib/features/filing-compare/compare/figures.ts';
import { foldPieces, sideOf } from '../../../src/lib/features/filing-compare/compare/fold.ts';
import {
  MAX_TOKENS,
  redline,
  type Piece,
} from '../../../src/lib/features/filing-compare/compare/redline.ts';
import {
  MAX_CHANGED_SENTENCES,
  sentenceChanges,
} from '../../../src/lib/features/filing-compare/compare/sentences.ts';
import { segment } from '../../../src/lib/features/filing-compare/parse/segment.ts';
import {
  SAMPLES,
  type SampleKind,
} from '../../../src/lib/features/filing-compare/samples/index.ts';

const compared = (kind: SampleKind): Comparison =>
  compareFilings(
    { period: 'prior', source: 'a', text: SAMPLES[kind].prior.text },
    { period: 'current', source: 'b', text: SAMPLES[kind].current.text },
  );

/** The pair whose current (or else prior) section has `label`. */
const pairNamed = (comparison: Comparison, label: string) => {
  const pair = comparison.pairs.find((each) => (each.current ?? each.prior)?.label === label);
  if (!pair) throw new Error(`no pair ${label}`);
  return pair;
};

const sideText = (pieces: readonly Piece[], side: 'prior' | 'current'): string =>
  sideOf(pieces, side)
    .map((piece) => piece.text)
    .join('');

describe('the pairs of a DART filing', () => {
  const comparison = compared('dart');

  it('follows each note to its new number, and says it moved', () => {
    const related = pairNamed(comparison, '특수관계자 거래');
    expect(related).toMatchObject({ status: 'modified', shift: { from: '14', to: '15' } });
    expect(related.risks).toEqual(['contingency', 'related-party']);
    expect(pairNamed(comparison, '차입금').shift).toEqual({ from: '13', to: '14' });
    expect(pairNamed(comparison, '우발부채 및 약정사항').shift).toEqual({ from: '15', to: '16' });
    // Moved but not changed: unchanged, its move still told.
    expect(pairNamed(comparison, '보고기간 후 사건')).toMatchObject({
      status: 'unchanged',
      shift: { from: '16', to: '17' },
      risks: [],
    });
  });

  it('marks what was added and removed, with its signals', () => {
    expect(pairNamed(comparison, '매각예정비유동자산')).toMatchObject({ status: 'added' });
    expect(pairNamed(comparison, '계속기업 관련 중요한 불확실성')).toMatchObject({
      status: 'added',
      risks: ['going-concern'],
    });
    expect(pairNamed(comparison, '재고자산의 순실현가능가치 평가')).toMatchObject({
      status: 'added',
      risks: ['audit-matter'],
    });
    expect(pairNamed(comparison, '수익인식의 기간귀속')).toMatchObject({
      status: 'modified',
      risks: ['audit-matter'],
    });
    expect(pairNamed(comparison, '기타사항').status).toBe('removed');
    expect(comparison.counts).toEqual({ added: 3, removed: 1, modified: 7, unchanged: 6 });
    expect(comparison.radar).toEqual({
      'going-concern': 2,
      contingency: 2,
      policy: 2,
      'audit-matter': 2,
      'related-party': 1,
    });
  });

  it("keeps the current year's order, each removed section after the one it followed", () => {
    const ids = comparison.pairs.map((pair) => pair.id);
    expect(ids.indexOf('5:-')).toBe(ids.indexOf('-:6') + 1);
    const currents = comparison.pairs.flatMap((pair) => (pair.current ? [pair.current.index] : []));
    expect(currents).toEqual([...currents].sort((a, b) => a - b));
  });
});

describe('the pairs of a 10-K', () => {
  const comparison = compared('sec');

  it('follows Note 11 Contingencies to Note 12 Commitments and Contingencies', () => {
    const contingencies = pairNamed(comparison, 'Commitments and Contingencies');
    expect(contingencies.prior?.label).toBe('Contingencies');
    expect(contingencies).toMatchObject({ status: 'modified', shift: { from: '11', to: '12' } });
    expect(contingencies.risks).toContain('contingency');
    expect(pairNamed(comparison, 'Restructuring').status).toBe('added');
  });

  it('marks a new critical audit matter and a changed one', () => {
    const goodwill = pairNamed(
      comparison,
      'Goodwill Impairment Assessment for the Energy Systems Reporting Unit',
    );
    expect(goodwill).toMatchObject({ status: 'added', risks: ['audit-matter'] });
    const revenue = pairNamed(comparison, 'Revenue Recognition for Multiple-Element Arrangements');
    expect(revenue).toMatchObject({ status: 'modified', risks: ['audit-matter'] });
    expect(pairNamed(comparison, 'Summary of Significant Accounting Policies').risks).toEqual([
      'policy',
    ]);
    expect(comparison.counts).toEqual({ added: 2, removed: 0, modified: 7, unchanged: 9 });
  });
});

describe('sections paired', () => {
  it('by their text when the title was rewritten, and not at all when nothing is alike', () => {
    const before = segment(
      '주석\n1. 일반사항\n회사는 1990년에 설립되어 전자부품을 제조하고 판매합니다.\n2. 리스\n회사는 사무실과 공장을 리스하고 있으며 사용권자산을 인식합니다.',
    ).sections;
    const after = segment(
      '주석\n1. 회사의 개요\n회사는 1990년에 설립되어 전자부품을 제조하고 판매합니다.\n2. 법인세\n이연법인세자산의 실현가능성을 매 보고기간 말 검토합니다.',
    ).sections;
    const pairs = alignSections(before, after);
    const general = pairs.find((pair) => pair.current?.label === '회사의 개요');
    expect(general?.prior?.label).toBe('일반사항');
    expect(general?.status).toBe('modified');
    expect(pairs.map((pair) => pair.status).sort()).toEqual([
      'added',
      'modified',
      'removed',
      'unchanged',
    ]);
  });

  it('as unchanged when only the spaces between words changed', () => {
    const pairs = alignSections(
      segment('Note 1 — Debt\nWe owe  $5   million.').sections,
      segment('Note 1 — Debt\nWe owe $5 million.').sections,
    );
    expect(pairs.map((pair) => pair.status)).toEqual(['unchanged']);
  });

  it('within moments for two filings of hundreds of sections', () => {
    const filing = (year: number) =>
      Array.from(
        { length: 400 },
        (_, at) =>
          `Note ${String(at + 1)} — Matters of kind ${String.fromCharCode(65 + (at % 26))}\nIn ${String(year)} the company reported matter ${String(at)} with amount ${String(at * year)}.`,
      ).join('\n');
    const started = performance.now();
    const comparison = compareFilings(
      { period: 'a', source: 'a', text: filing(2025) },
      { period: 'b', source: 'b', text: filing(2026) },
    );
    expect(comparison.pairs.length).toBeGreaterThanOrEqual(400);
    expect(performance.now() - started).toBeLessThan(5000);
  });
});

describe('the signals of risk', () => {
  it('are read from the sentences that changed, not from those both years have', () => {
    const changes = sentenceChanges(
      '회사는 계속기업으로서의 존속능력이 있습니다. 매출은 증가했다.',
      '회사는 계속기업으로서의 존속능력이 있습니다. 매출은 감소했다.',
    );
    expect(changes).toEqual({ removed: ['매출은 증가했다.'], added: ['매출은 감소했다.'] });
    const pairs = alignSections(
      segment('Note 1 — Basis\nThere is substantial doubt. Sales rose.').sections,
      segment('Note 1 — Basis\nThere is substantial doubt. Sales fell.').sections,
    );
    const comparison = compareFilings(
      {
        period: 'a',
        source: 'a',
        text: 'Note 1 — Basis\nThere is substantial doubt. Sales rose.\nNote 2 — Other\nNothing.',
      },
      {
        period: 'b',
        source: 'b',
        text: 'Note 1 — Basis\nThere is substantial doubt. Sales fell.\nNote 2 — Other\nNothing.',
      },
    );
    expect(pairs[0]?.status).toBe('modified');
    expect(comparison.pairs[0]?.risks).toEqual([]);
  });

  it('count each sentence as many times as it is written', () => {
    expect(sentenceChanges('A rose. A rose.', 'A rose.')).toEqual({
      removed: ['A rose.'],
      added: [],
    });
  });
});

describe('a redline', () => {
  it('by words keeps a number with its separators whole', () => {
    const { pieces, fellBack } = redline('매출은 1,200억원이다.', '매출은 1,350억원이다.', 'word');
    expect(fellBack).toBe(false);
    expect(pieces).toEqual([
      { step: 'same', text: '매출은 ' },
      { step: 'removed', text: '1,200' },
      { step: 'added', text: '1,350' },
      { step: 'same', text: '억원이다.' },
    ]);
  });

  it('by sentences takes a sentence out and writes another in', () => {
    const { pieces } = redline(
      'Sales rose. Costs fell. Debt grew.',
      'Sales rose. Costs rose. Debt grew.',
      'sentence',
    );
    expect(pieces.filter((piece) => piece.step !== 'same')).toEqual([
      { step: 'removed', text: 'Costs fell.' },
      { step: 'added', text: 'Costs rose.' },
    ]);
  });

  it('gives back both texts whole, whatever the texts', () => {
    let seed = 7;
    const random = () => {
      seed = (seed * 1103515245 + 12345) % 2 ** 31;
      return seed / 2 ** 31;
    };
    const WORDS = [
      'the',
      'note',
      '주석',
      '1,200',
      '(3.5)',
      '\t',
      ' ',
      '\n',
      '\n\n',
      '.',
      '다.',
      'KAM',
    ];
    const text = () =>
      Array.from(
        { length: Math.floor(random() * 60) },
        () => WORDS[Math.floor(random() * WORDS.length)],
      ).join('');
    for (let round = 0; round < 200; round += 1) {
      const before = text();
      const after = random() < 0.3 ? before : text();
      for (const level of ['word', 'sentence'] as const) {
        const { pieces } = redline(before, after, level, round % 3 === 0 ? 50 : undefined);
        expect(sideText(pieces, 'prior')).toBe(before);
        expect(sideText(pieces, 'current')).toBe(after);
        // No piece is empty on both sides.
        expect(pieces.every((piece) => `${piece.text}${piece.was ?? ''}` !== '')).toBe(true);
      }
    }
  });

  it('falls back to whole paragraphs, and says so, past its budget or its tokens', () => {
    const before = Array.from({ length: 40 }, (_, at) => `word${String(at)}`).join(' ');
    const after = Array.from({ length: 40 }, (_, at) => `word${String(at * 7)}`).join(' ');
    const starved = redline(`Kept.\n\n${before}`, `Kept.\n\n${after}`, 'word', 10);
    expect(starved.fellBack).toBe(true);
    expect(starved.pieces.filter((piece) => piece.step !== 'same')).toEqual([
      { step: 'removed', text: before },
      { step: 'added', text: after },
    ]);
    const huge = (letter: string) => Array.from({ length: MAX_TOKENS }, () => letter).join(' ');
    const long = redline(huge('a'), huge('b'), 'word');
    expect(long.fellBack).toBe(true);
    expect(sideText(long.pieces, 'current')).toBe(huge('b'));
  });

  it('is folded where a long run is shared, with what was left out counted', () => {
    const shared = 'x '.repeat(600);
    const { pieces } = redline(`${shared}old ${shared}`, `${shared}new ${shared}`, 'word');
    const folded = foldPieces(pieces);
    const marks = folded.filter((piece) => piece.step === 'folded');
    expect(marks).toHaveLength(2);
    const kept = folded.reduce(
      (sum, piece) => sum + (piece.step === 'folded' ? piece.count : piece.text.length),
      0,
    );
    expect(kept).toBe(pieces.reduce((sum, piece) => sum + piece.text.length, 0));
    expect(folded.find((piece) => piece.step === 'removed')).toEqual({
      step: 'removed',
      text: 'old',
    });
    expect(foldPieces([{ step: 'same', text: 'short' }])).toEqual([
      { step: 'same', text: 'short' },
    ]);
  });
});

describe('amounts', () => {
  it('are read as filings write them, and a year or a note number is none', () => {
    expect(amountOf('(1,200)')).toEqual({ value: -1200, decimals: 0, percent: false });
    expect(amountOf('△300')).toEqual({ value: -300, decimals: 0, percent: false });
    expect(amountOf('$ 1,284.6')).toEqual({ value: 1284.6, decimals: 1, percent: false });
    expect(amountOf('12.5%')).toEqual({ value: 12.5, decimals: 1, percent: true, suffix: '%' });
    expect(amountOf('—')).toEqual({ value: 0, decimals: 0, percent: false });
    expect(amountOf('2026')).toBeUndefined();
    expect(amountOf('5, 14')).toBeUndefined();
    expect(amountOf('revenue')).toBeUndefined();
  });

  it('are refused at once in a cell of a long run of spaces', () => {
    const started = performance.now();
    expect(amountOf(`△${' '.repeat(200_000)}x`)).toBeUndefined();
    expect(performance.now() - started).toBeLessThan(100);
  });

  it('are written with their sign and digits, a change from nothing having no percent', () => {
    expect(formatAmount(-1234567.891, 2)).toBe('-1,234,567.89');
    expect(formatAmount(-0.001, 2)).toBe('0.00');
    expect(formatChange(41.3, 1)).toBe('+41.3');
    expect(formatChange(-5, 0)).toBe('-5');
    expect(formatChange(0, 0)).toBe('0');
    expect(percentChange(0, 5)).toBeUndefined();
    expect(percentChange(-200, -100)).toBe(50);
  });
});

describe('the figures of a section', () => {
  it('pair the items of the two years, with the change and the change in percent', () => {
    const prior = '(단위: 백만원)\n구분\t전기\n매출\t1,190.2\n영업이익\t(500)\n제거된 항목\t1,000';
    const current = '(단위: 백만원)\n구분\t당기\n매출\t1,231.5\n영업이익\t250\n새 항목\t700';
    expect(unitOf(current)).toBe('백만원');
    const changes = figureChanges(prior, current);
    expect(changes.map((change) => change.label)).toEqual([
      '매출',
      '영업이익',
      '새 항목',
      '제거된 항목',
    ]);
    expect(changes[0]).toMatchObject({ change: 41.3, decimals: 1 });
    expect(changes[0]?.percent).toBeCloseTo(3.47, 2);
    expect(changes[1]).toMatchObject({ change: 750, percent: 150 });
    expect(changes[2]).toMatchObject({ prior: undefined, change: undefined, percent: undefined });
  });

  it("read the 10-K's segment table", () => {
    const comparison = compared('sec');
    const mdna = comparison.pairs.find((pair) => pair.current?.number === '7');
    if (!mdna?.prior || !mdna.current) throw new Error('no Item 7');
    const figures = figureChanges(mdna.prior.body, mdna.current.body);
    expect(figures.length).toBeGreaterThanOrEqual(3);
    expect(figures.every((figure) => figure.prior && figure.current)).toBe(true);
  });
});

describe('the pairs shown', () => {
  const comparison = compared('dart');

  it('are the changes by default, one status, or all, and those that hold the words sought', () => {
    const count = (filter: Parameters<typeof shows>[1], query = '') =>
      comparison.pairs.filter((pair) => shows(pair, filter, query)).length;
    expect(count('changes')).toBe(11);
    expect(count('all')).toBe(17);
    expect(count('unchanged')).toBe(6);
    expect(count('all', '특수관계자')).toBeGreaterThanOrEqual(1);
    expect(count('all', '  KAM ')).toBe(count('all', 'kam'));
    expect(count('removed', '특수관계자')).toBe(0);
  });
});

describe('what the first round of review found', () => {
  const both = (prior: string, current: string): Comparison =>
    compareFilings(
      { period: 'FY 2025', source: 'a', text: prior },
      { period: 'FY 2026', source: 'b', text: current },
    );

  it('reads every sentence that changed for signals, past the most a pair keeps to show', () => {
    const matters = (year: number) =>
      Array.from(
        { length: MAX_CHANGED_SENTENCES + 60 },
        (_, at) => `Matter ${String(at)} was settled in ${String(year)}.`,
      ).join('\n');
    const tail = 'Note 6 — Leases\nWe lease our offices.';
    const comparison = both(
      `Note 5 — Other matters\n${matters(2025)}\n${tail}`,
      `Note 5 — Other matters\n${matters(2026)}\nThere is substantial doubt about our ability to continue as a going concern.\n${tail}`,
    );
    const other = pairNamed(comparison, 'Other matters');
    expect(other.changes.added).toHaveLength(MAX_CHANGED_SENTENCES);
    expect(other.changes.removed).toHaveLength(MAX_CHANGED_SENTENCES);
    expect(other.risks).toContain('going-concern');
    expect(comparison.radar['going-concern']).toBe(1);
  });

  it("says a note's heading changed when its text did not", () => {
    const body = 'We recognize revenue when control of the goods passes to the customer.';
    const leases = 'Note 4 — Leases\nWe lease our offices and warehouses for ten years.';
    const comparison = both(
      `Note 3 — Revenue\n${body}\n${leases}`,
      `Note 3 — Revenue from contracts with customers\n${body}\n${leases}`,
    );
    const revenue = pairNamed(comparison, 'Revenue from contracts with customers');
    expect(revenue).toMatchObject({
      status: 'modified',
      changes: { removed: [], added: [] },
      renamed: { from: 'Note 3 — Revenue', to: 'Note 3 — Revenue from contracts with customers' },
    });
    // A note that only moved to another number has no new heading, nor does one unchanged.
    expect(pairNamed(comparison, 'Leases').renamed).toBeUndefined();
    const moved = both(
      `Note 3 — Revenue\n${body}\n${leases}`,
      `Note 4 — Revenue\n${body}\n${leases.replace('Note 4', 'Note 5')}`,
    );
    expect(moved.pairs.map((pair) => [pair.status, pair.shift?.to, pair.renamed])).toEqual([
      ['unchanged', '4', undefined],
      ['unchanged', '5', undefined],
    ]);
  });

  it('says no heading changed of text cut into paragraphs, which has none, nor in the samples but a real one', () => {
    const comparison = both(
      'We sell parts and service to airlines around the world.\n\nWe expect growth in the coming year, as orders rose.',
      'We now sell parts and service to airlines around the world.\n\nWe expect growth in the coming year, as orders rose.',
    );
    expect(comparison.prior.segmented.by).toBe('paragraphs');
    expect(comparison.pairs.some((pair) => pair.status === 'modified')).toBe(true);
    expect(comparison.pairs.map((pair) => pair.renamed)).toEqual([undefined, undefined]);
    const renamed = (['dart', 'sec'] as const).flatMap((kind) =>
      compared(kind).pairs.flatMap((pair) => (pair.renamed ? [pair.renamed] : [])),
    );
    // The samples' one heading written anew is a note's, its words widened.
    expect(renamed).toEqual([
      { from: 'Note 11 — Contingencies', to: 'Note 12 — Commitments and Contingencies' },
    ]);
  });
});
