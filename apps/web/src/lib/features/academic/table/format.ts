/**
 * Numbers as tables print them: a fixed number of decimals, counts with
 * thousands separators, a hyphen-minus for negatives, and nothing for a
 * number that is not one (an undefined statistic is an empty cell).
 */

/** `value` to `decimals` places; empty for NaN or an infinity. Negative zero prints as zero. */
export function fixed(value: number, decimals: number): string {
  if (!Number.isFinite(value)) return '';
  const text = value.toFixed(decimals);
  return /^-0(?:\.0*)?$/.test(text) ? text.slice(1) : text;
}

/** A count with thousands separators: 12,345. */
export function count(value: number): string {
  if (!Number.isFinite(value)) return '';
  const digits = String(Math.round(Math.abs(value)));
  const grouped = digits.replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  return value < 0 ? `-${grouped}` : grouped;
}

/** A value in parentheses, as a t statistic or a standard error is printed under its coefficient. */
export function parenthesized(value: number, decimals: number): string {
  const text = fixed(value, decimals);
  return text ? `(${text})` : '';
}

/** The decimals a table may be given. */
export const DECIMALS = [2, 3, 4] as const;
export type Decimals = (typeof DECIMALS)[number];
