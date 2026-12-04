/**
 * The numbers of a number property (`insights-stats.ts`): quartiles worked
 * out by hand, missing and non-finite values, huge and tiny ones, and the
 * sum and median agreeing with the table's summary row on the same cards.
 */
import { describe, expect, it } from 'vitest';

import { distributionOf } from '$lib/features/board-insights/insights-math.ts';
import {
  cardStats,
  compensatedSum,
  numberOf,
  quantile,
  statsByBucket,
  statsOf,
} from '$lib/features/board-insights/insights-stats.ts';
import { CALCULATIONS } from '$lib/logic/calculations.ts';
import type { DisplayContext } from '$lib/logic/format.ts';

import { card, HOURS, NAMES, sixCards, STATUS } from './fixtures.ts';

const CONTEXT: DisplayContext = { locale: 'en-US', timeZone: 'UTC' };

describe('reading a value', () => {
  it('reads what the summary row reads, and nothing that is no finite number', () => {
    expect(numberOf(card('x', { hours: '12.5' }), 'hours')).toBe(12.5);
    expect(numberOf(card('x', { hours: ' -3 ' }), 'hours')).toBe(-3);
    expect(numberOf(card('x', { hours: '1e3' }), 'hours')).toBe(1000);
    expect(numberOf(card('x', { hours: '0' }), 'hours')).toBe(0);
    expect(numberOf(card('x', { hours: '' }), 'hours')).toBeUndefined();
    expect(numberOf(card('x', { hours: 'n/a' }), 'hours')).toBeUndefined();
    expect(numberOf(card('x', { hours: 'Infinity' }), 'hours')).toBeUndefined();
    expect(numberOf(card('x', { hours: '1e999' }), 'hours')).toBeUndefined();
    expect(numberOf(card('x', { hours: ['1'] }), 'hours')).toBeUndefined();
    expect(numberOf(card('x'), 'hours')).toBeUndefined();
  });
});

describe('quantiles', () => {
  it('interpolate between the closest ranks (method 7)', () => {
    const sorted = [4, 12, 30, 80];
    expect(quantile(sorted, 0)).toBe(4);
    expect(quantile(sorted, 0.25)).toBe(10); // rank 0.75: 4 + 0.75 × 8
    expect(quantile(sorted, 0.5)).toBe(21); // the mean of 12 and 30
    expect(quantile(sorted, 0.75)).toBe(42.5); // rank 2.25: 30 + 0.25 × 50
    expect(quantile(sorted, 1)).toBe(80);
    expect(quantile([7], 0.25)).toBe(7);
    expect(quantile([1, 2, 3, 4, 5], 0.5)).toBe(3);
    expect(Number.isNaN(quantile([], 0.5))).toBe(true);
  });

  it('stay finite between huge values of both signs', () => {
    const huge = Number.MAX_VALUE;
    expect(quantile([-huge, huge], 0.5)).toBe(0);
    expect(quantile([-huge, huge], 0.75)).toBeCloseTo(huge / 2, -300);
  });
});

describe('the summary', () => {
  it('counts, sums and spreads the values, the empty and the wrong ones missing', () => {
    expect(cardStats(sixCards(), 'hours')).toEqual({
      count: 4,
      missing: 2,
      sum: 126,
      mean: 31.5,
      median: 21,
      p25: 10,
      p75: 42.5,
      min: 4,
      max: 80,
    });
  });

  it('has no numbers but the counts where there is no value', () => {
    const stats = statsOf([], 3);
    expect(stats.count).toBe(0);
    expect(stats.missing).toBe(3);
    expect(stats.sum).toBe(0);
    for (const value of [stats.mean, stats.median, stats.p25, stats.p75, stats.min, stats.max]) {
      expect(Number.isNaN(value)).toBe(true);
    }
  });

  it('keeps a mean of huge values finite, and the small values a plain sum drops', () => {
    const huge = statsOf([Number.MAX_VALUE, Number.MAX_VALUE], 2);
    expect(huge.sum).toBe(Number.POSITIVE_INFINITY);
    expect(huge.mean).toBe(Number.MAX_VALUE);
    expect(compensatedSum([1e16, 1, 1, -1e16])).toBe(2);
    expect(compensatedSum([0.1, 0.2, 0.3])).toBe(0.6);
  });

  it('sums and averages huge values of both signs without overflowing on the way', () => {
    const MAX = Number.MAX_VALUE;
    const summed = (values: number[]) => {
      const stats = statsOf(values, values.length);
      return [stats.sum, stats.mean];
    };
    expect(summed([-MAX, MAX])).toEqual([0, 0]);
    expect(summed([MAX, -MAX])).toEqual([0, 0]);
    expect(summed([-MAX, 0, MAX])).toEqual([0, 0]);
    expect(summed([-MAX, -MAX, MAX, MAX])).toEqual([0, 0]);
    expect(summed([MAX, MAX, -MAX])).toEqual([MAX, MAX / 3]);
    // Where the whole is too large to be a number, the sum says so and the mean does not.
    expect(summed([MAX, MAX])).toEqual([Number.POSITIVE_INFINITY, MAX]);
    expect(summed([-MAX, -MAX])).toEqual([Number.NEGATIVE_INFINITY, -MAX]);
    expect(summed([MAX, MAX, MAX, 1])).toEqual([Number.POSITIVE_INFINITY, (MAX / 4) * 3]);
    expect(compensatedSum([-MAX, -MAX, MAX, MAX, 1e16, 1, 1, -1e16])).toBe(2);
  });

  it('agrees with the summary row of a table on the sum and the median', () => {
    const cards = sixCards().filter((one) => numberOf(one, 'hours') !== undefined);
    const stats = cardStats(cards, 'hours');
    expect(String(stats.sum)).toBe(CALCULATIONS.sum(cards, HOURS, CONTEXT));
    expect(String(stats.median)).toBe(CALCULATIONS.median(cards, HOURS, CONTEXT));
  });

  it('sums up each part of a distribution in its order', () => {
    const cards = sixCards();
    const lines = statsByBucket(cards, 'hours', distributionOf(cards, STATUS, NAMES).buckets);
    expect(lines.map((line) => [line.label, line.stats.count, line.stats.sum])).toEqual([
      ['Planned', 1, 80],
      ['In progress', 1, 30],
      ['In review', 0, 0],
      ['Blocked', 0, 0],
      ['Done', 1, 12],
      ['No value', 1, 4],
    ]);
    expect(lines[0]?.stats.missing).toBe(1);
  });
});
