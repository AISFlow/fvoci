/**
 * The geometry of the insights' charts (`insights-chart.ts`): labels cut to
 * fit (Hangul twice as wide as Latin, an emoji never cut in two), bars to
 * scale with their parts parted by a gap, donut slices that make the whole
 * ring, the smallest parts folded into "Other", and legends that wrap.
 */
import { describe, expect, it } from 'vitest';

import {
  arcPath,
  barLayout,
  barPath,
  donutLayout,
  donutSlices,
  fitLabel,
  foldParts,
  FOLDED_KEY,
  legendLayout,
  ROW_HEIGHT,
  textWidth,
} from '$lib/features/board-insights/insights-chart.ts';

const part = (key: string, count: number, color = 'option-blue') => ({
  key,
  label: key,
  count,
  color,
});

describe('labels', () => {
  it('estimates Hangul as one em and Latin as 0.6 em', () => {
    expect(textWidth('abcde', 10)).toBe(30);
    expect(textWidth('가나다', 10)).toBe(30);
    expect(textWidth('', 10)).toBe(0);
  });

  it('cuts a long label with an ellipsis to fit, never inside a character', () => {
    expect(fitLabel('Planned', 200)).toBe('Planned');
    const cut = fitLabel('매우 긴 한국어 상태 이름과 English words together', 100);
    expect(cut.endsWith('…')).toBe(true);
    expect(textWidth(cut)).toBeLessThanOrEqual(100);
    const family = '👨‍👩‍👧‍👦';
    const emoji = fitLabel(`${family}${family}${family}${family}${family}`, 40);
    expect(emoji.replace('…', '').length % family.length).toBe(0);
    expect(fitLabel('abc', 0)).toBe('…');
  });
});

describe('bars', () => {
  const rows = [
    { key: 'a', label: 'Planned', parts: [part('a', 4)] },
    { key: 'b', label: 'Done', parts: [part('b', 2)] },
    { key: 'c', label: 'Blocked', parts: [part('c', 0)] },
  ];

  it('scales the longest bar to the plot and the others to it', () => {
    const layout = barLayout(rows, 400);
    expect(layout.width).toBe(400);
    expect(layout.height).toBe(3 * ROW_HEIGHT);
    const [first, second, third] = layout.rows;
    expect(first?.parts[0]?.width).toBe(layout.plotWidth);
    expect(second?.parts[0]?.width).toBe(layout.plotWidth / 2);
    expect(third?.parts).toEqual([]);
    expect(third?.valueX).toBe(layout.plotX + 6);
    expect(layout.rows.map((row) => row.y)).toEqual([0, 44, 88]);
    expect(layout.labelWidth).toBeLessThanOrEqual(160);
  });

  it('parts touching parts with a gap, the whole as long as its total', () => {
    const stacked = barLayout(
      [{ key: 'x', label: 'Ada', parts: [part('p', 1), part('q', 1), part('r', 2)] }],
      400,
    );
    const [p, q, r] = stacked.rows[0]?.parts ?? [];
    expect(q && p && q.x - (p.x + p.width)).toBeCloseTo(2);
    expect(r && q && r.x - (q.x + q.width)).toBeCloseTo(2);
    expect(r && p && r.x + r.width - p.x).toBeCloseTo(stacked.plotWidth);
  });

  it('keeps a bar of many small parts, its gaps and its total inside a phone-wide chart', () => {
    const parts = [part('big', 1000), ...Array.from({ length: 20 }, (_, at) => part(`s${at}`, 1))];
    for (let width = 310; width <= 340; width += 1) {
      const layout = barLayout(
        [
          { key: 'someone', label: 'Someone', parts },
          { key: 'ada', label: 'Ada', parts: [part('one', 3)] },
        ],
        width,
      );
      const plotEnd = layout.plotX + layout.plotWidth;
      for (const row of layout.rows) {
        let before = layout.plotX;
        for (const one of row.parts) {
          expect(one.x).toBeGreaterThanOrEqual(before);
          expect(one.width).toBeGreaterThan(0);
          before = one.x + one.width;
        }
        expect(before).toBeLessThanOrEqual(plotEnd);
        expect(row.valueX + textWidth(String(row.total))).toBeLessThanOrEqual(width);
      }
      const [big, ...small] = layout.rows[0]?.parts ?? [];
      // Every small part shows, 2 px at the least, parted by 2 px; the large one takes the rest.
      for (const one of small) expect(one.width).toBeGreaterThanOrEqual(2 - 1e-9);
      expect(small).toHaveLength(20);
      expect(big?.width).toBeGreaterThan(small[0]?.width ?? 0);
      const last = layout.rows[0]?.parts.at(-1);
      expect(last && last.x + last.width).toBeCloseTo(plotEnd, 9);
    }
  });

  it('narrows the parts and gaps alike where even their least widths do not fit', () => {
    const many = Array.from({ length: 100 }, (_, at) => part(`p${at}`, 1));
    const layout = barLayout([{ key: 'x', label: 'Ada', parts: many }], 160);
    const parts = layout.rows[0]?.parts ?? [];
    expect(parts).toHaveLength(100);
    for (const [at, one] of parts.entries()) {
      expect(one.width).toBeGreaterThan(0);
      const next = parts[at + 1];
      if (next) expect(next.x).toBeGreaterThan(one.x + one.width);
    }
    const last = parts.at(-1);
    expect(last && last.x + last.width).toBeLessThanOrEqual(layout.plotX + layout.plotWidth + 1e-9);
  });

  it('makes room after the plot for the widest total as it is written', () => {
    const write = (value: number): string => value.toLocaleString('en-US');
    const layout = barLayout(
      [{ key: 'x', label: 'Ada', parts: [part('x', 1_234_567)] }],
      320,
      write,
    );
    const row = layout.rows[0];
    expect(row && row.valueX + textWidth(write(row.total))).toBeLessThanOrEqual(320);
  });

  it('gives a narrow phone a label column of 40 % at most and keeps the plot', () => {
    const layout = barLayout(
      [{ key: 'x', label: '아주 긴 담당자 이름이 있는 줄입니다', parts: [part('x', 1)] }],
      320,
    );
    expect(layout.labelWidth).toBe(128);
    expect(layout.rows[0]?.shown.endsWith('…')).toBe(true);
    expect(layout.plotX + layout.plotWidth).toBeLessThanOrEqual(320);
  });

  it('rounds the end of a bar alone, square at its baseline', () => {
    expect(barPath(10, 0, 50, 20, true)).toBe(
      'M10,0 H56 A4,4 0 0 1 60,4 V16 A4,4 0 0 1 56,20 H10 Z',
    );
    expect(barPath(10, 0, 50, 20, false)).toBe('M10,0 H60 V20 H10 Z');
    expect(barPath(0, 0, 2, 20, true)).toContain('A1,1');
  });
});

describe('the donut', () => {
  it('shares the ring by counts, the empty parts left out', () => {
    const slices = donutSlices([part('a', 3), part('b', 1), part('c', 0)], 100, 100, 90, 54);
    expect(slices.map((slice) => [slice.key, slice.share])).toEqual([
      ['a', 0.75],
      ['b', 0.25],
    ]);
    expect(slices[0]?.path).toContain('A90,90 0 1 1');
    expect(slices[1]?.path).toContain('A90,90 0 0 1');
  });

  it('draws a part that is the whole as a full ring', () => {
    const [whole] = donutSlices([part('a', 5)], 50, 50, 40, 24);
    expect(whole?.share).toBe(1);
    expect(whole?.path.match(/A40,40/g)).toHaveLength(2);
    expect(arcPath(50, 50, 40, 24, 0, Math.PI * 2)).toContain('M50,26');
  });

  it('folds the smallest parts into "Other", keeping the order of the rest', () => {
    const parts = ['a', 'b', 'c', 'd'].map((key, at) => part(key, [5, 1, 4, 2][at] ?? 0));
    const folded = foldParts(parts, 3, 'Other');
    expect(folded.map((one) => [one.key, one.count, one.folded])).toEqual([
      ['part:a', 5, ['a']],
      ['part:c', 4, ['c']],
      [FOLDED_KEY, 3, ['b', 'd']],
    ]);
    expect(foldParts(parts, 4, 'Other')).toHaveLength(4);
  });

  it('keys "Other" apart from every part, an option named "other" or "folded" too', () => {
    const keys = ['other', 'folded', 'part:a', 'a', 'b', 'c', 'd', 'e', 'f', 'g'];
    // "other", "folded" and "part:a" the smallest, folded; then the largest, kept.
    for (const counts of [
      [1, 1, 1, 9, 9, 9, 9, 9, 9, 9],
      [9, 9, 9, 9, 9, 9, 9, 1, 1, 1],
    ]) {
      const parts = keys.map((key, at) => part(key, counts[at] ?? 0));
      const folded = foldParts(parts, 8, 'Other');
      const shown = folded.map((one) => one.key);
      expect(new Set(shown).size).toBe(shown.length);
      expect(shown.filter((key) => key === FOLDED_KEY)).toHaveLength(1);
      expect(folded.flatMap((one) => one.folded).sort()).toEqual([...keys].sort());
      const other = folded.find((one) => one.key === FOLDED_KEY);
      expect(other?.count).toBe(3);
    }
  });

  it('sets the legend beside the donut where there is room, under it on a phone', () => {
    const wide = donutLayout([part('a', 1), part('b', 1)], 640);
    expect(wide.rows[0]?.x).toBeGreaterThan(wide.outer * 2);
    expect(wide.rows[0]?.y).toBe(0);
    const narrow = donutLayout([part('a', 1), part('b', 1)], 340);
    expect(narrow.rows[0]?.x).toBe(0);
    expect(narrow.rows[0]?.y).toBeGreaterThan(narrow.outer * 2);
    expect(narrow.height).toBe((narrow.rows[1]?.y ?? 0) + ROW_HEIGHT);
    expect(narrow.cx).toBe(170);
  });
});

describe('the legend', () => {
  it('wraps its items into lines no wider than the chart', () => {
    const items = ['Planned', 'In progress', 'Blocked', 'Done'].map((label) => ({
      key: label,
      label,
      color: 'option-gray',
    }));
    const one = legendLayout(items, 600);
    expect(one.height).toBe(20);
    const wrapped = legendLayout(items, 160);
    expect(wrapped.height).toBeGreaterThan(20);
    expect(wrapped.places.every((place) => place.x < 160)).toBe(true);
    expect(legendLayout([], 300).height).toBe(0);
  });
});
