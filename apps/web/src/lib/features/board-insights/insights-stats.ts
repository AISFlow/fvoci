/**
 * The numbers of a number property, summed up: over all the cards and per
 * part of a distribution (insights-math.ts).
 *
 * A value is read as the table's summary row reads it (`calculations.ts`:
 * `parseFloat` of what is stored), so a sum and a median here are the ones
 * that row shows for the same cards. A value that is empty, is no number, or
 * is no finite one is "missing": counted as such, and in nothing else.
 *
 * Quartiles are interpolated between the closest ranks (Hyndman and Fan's
 * method 7, Excel's `PERCENTILE.INC`, NumPy's default), so the median is
 * the mean of the middle two of an even count, as the summary row has it.
 * The sum is compensated (Neumaier), so adding many small values to a large
 * one loses none of them. Where a partial sum of huge values passes the
 * largest number although the whole does not (−MAX, −MAX, MAX, MAX), the
 * values are summed again scaled down by a power of two, which no partial sum
 * can then pass; the sum is infinite only where the whole is that large. The
 * mean is that sum over the count, taken from the scaled sum where the whole
 * is too large, so it is finite wherever the values are.
 */
import { cardProperty, plainPropertyValue, type Card } from '$lib/logic/wire.ts';

import type { Bucket } from './insights-math.ts';

/** The summary of the values of some cards. */
export interface NumberStats {
  /** Cards with a finite value. */
  count: number;
  /** Cards with none: empty, no number, or not finite. */
  missing: number;
  sum: number;
  mean: number;
  median: number;
  p25: number;
  p75: number;
  min: number;
  max: number;
}

/** One line of a breakdown: a part's name and colour, and its numbers (none where it has no card). */
export interface NumberLine {
  key: string;
  label: string;
  color: string;
  stats: NumberStats;
}

/** The value of a card's number property; undefined where there is no finite one. */
export function numberOf(card: Card, propertyId: string): number | undefined {
  const plain = plainPropertyValue(cardProperty(card, propertyId));
  if (typeof plain !== 'string' || plain.trim() === '') return undefined;
  const value = Number.parseFloat(plain);
  return Number.isFinite(value) ? value : undefined;
}

/** The `p`-quantile (0 to 1) of ascending `sorted` values, interpolated between the closest ranks. */
export function quantile(sorted: readonly number[], p: number): number {
  if (sorted.length === 0) return Number.NaN;
  const at = (sorted.length - 1) * Math.min(1, Math.max(0, p));
  const below = Math.floor(at);
  const low = sorted[below] ?? Number.NaN;
  const high = sorted[Math.min(below + 1, sorted.length - 1)] ?? low;
  const fraction = at - below;
  // Interpolated as low + fraction × (high − low), unless that difference overflows.
  if (fraction === 0 || low === high) return low;
  const step = high - low;
  return Number.isFinite(step) ? low + fraction * step : low * (1 - fraction) + high * fraction;
}

/** The sum of `values` times `scale`, with the low digits a plain sum drops kept (Neumaier's). */
function neumaier(values: readonly number[], scale: number): number {
  let sum = 0;
  let lost = 0;
  for (const raw of values) {
    const value = raw * scale;
    const next = sum + value;
    lost += Math.abs(sum) >= Math.abs(value) ? sum - next + value : value - next + sum;
    sum = next;
  }
  return Number.isFinite(sum) ? sum + lost : sum;
}

/**
 * The sum of finite `values` and their mean (NaN where there are none), with
 * no partial sum overflowing where the whole does not.
 */
function sumAndMean(values: readonly number[]): { sum: number; mean: number } {
  const count = values.length;
  if (count === 0) return { sum: 0, mean: Number.NaN };
  const plain = neumaier(values, 1);
  if (Number.isFinite(plain) || !values.every(Number.isFinite)) {
    return { sum: plain, mean: plain / count };
  }
  // A power of two at most 1 / count: no partial sum of the scaled values passes MAX.
  const scale = 2 ** -Math.ceil(Math.log2(count));
  const scaled = neumaier(values, scale);
  return { sum: scaled / scale, mean: scaled / count / scale };
}

/** The sum of `values`, compensated, and infinite only where the whole is too large to be a number. */
export function compensatedSum(values: readonly number[]): number {
  return sumAndMean(values).sum;
}

/** The summary of `values`, of `cards` cards in all (those without a value are the missing). */
export function statsOf(values: readonly number[], cards: number): NumberStats {
  const sorted = [...values].sort((one, other) => one - other);
  const { sum, mean } = sumAndMean(sorted);
  return {
    count: sorted.length,
    missing: Math.max(0, cards - sorted.length),
    sum,
    mean,
    median: quantile(sorted, 0.5),
    p25: quantile(sorted, 0.25),
    p75: quantile(sorted, 0.75),
    min: sorted[0] ?? Number.NaN,
    max: sorted.at(-1) ?? Number.NaN,
  };
}

/** The summary of the values `cards` hold of a number property. */
export function cardStats(cards: readonly Card[], propertyId: string): NumberStats {
  const values = cards.flatMap((card) => numberOf(card, propertyId) ?? []);
  return statsOf(values, cards.length);
}

/** The summary of a number property per part (`buckets`), the parts in their order. */
export function statsByBucket(
  cards: readonly Card[],
  propertyId: string,
  buckets: readonly Bucket[],
): NumberLine[] {
  const byId = new Map(cards.map((card) => [card.id, card]));
  return buckets.map((bucket) => ({
    key: bucket.key,
    label: bucket.label,
    color: bucket.color,
    stats: cardStats(
      bucket.cardIds.flatMap((id) => byId.get(id) ?? []),
      propertyId,
    ),
  }));
}
