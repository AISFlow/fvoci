/**
 * The units a filing's amounts are written in, and how an amount of one
 * year is read in the other's: a section's unit (`(단위: 백만원)`,
 * `(in thousands)`) or a cell's own (`500억원`). Won in their thousands,
 * millions and hundreds of millions convert into one another, as do the
 * thousands, millions and billions an English filing counts in; won never
 * into those, and a unit of no known scale (`주`, `USD`) only into itself.
 * Of English units, shares (`in thousands of shares`) never convert into
 * money, nor one currency named (`in millions of USD`) into another
 * (`in thousands of EUR`); a unit that names none is in the filing's own.
 * What a unit makes an exception of (`except per share data`) is not what
 * it counts. A year that names no unit is read in the other's, as it
 * always was.
 */

/** What a unit multiplies its amounts by, what it counts, and the currency it names. */
interface Scale {
  factor: number;
  counts: 'won' | 'shares' | 'money';
  currency: string | undefined;
}

/** Won, by the words of their scales. */
const WON: ReadonlyMap<string, number> = new Map([
  ['원', 1],
  ['천원', 1e3],
  ['백만원', 1e6],
  ['억원', 1e8],
  ['십억원', 1e9],
  ['조원', 1e12],
]);
/** The scales an English filing counts in: `(in millions)`, `(in thousands, except per share data)`. */
const COUNTED: ReadonlyMap<string, number> = new Map([
  ['thousands', 1e3],
  ['millions', 1e6],
  ['billions', 1e9],
]);

/** The currencies an English unit names, by their codes. */
const CURRENCIES: readonly (readonly [string, RegExp])[] = [
  // Dollars named by their country first: `C$`, `Canadian dollars` are no U.S. dollars.
  ['CAD', /\bC\$|\b(?:cad|canadian\s+dollars?)\b/i],
  ['AUD', /\bA\$|\b(?:aud|australian\s+dollars?)\b/i],
  ['HKD', /\bHK\$|\b(?:hkd|hong\s+kong\s+dollars?)\b/i],
  ['SGD', /\bS\$|\b(?:sgd|singapore\s+dollars?)\b/i],
  ['TWD', /\bNT\$|\b(?:twd|new\s+taiwan\s+dollars?)\b/i],
  ['USD', /\$|\b(?:usd|dollars?)\b/i],
  ['EUR', /€|\b(?:eur|euros?)\b/i],
  ['KRW', /₩|\b(?:krw|won)\b/i],
  ['JPY', /¥|\b(?:jpy|yen)\b/i],
  ['GBP', /£|\b(?:gbp|pounds?)\b/i],
  ['CNY', /\b(?:cny|rmb|renminbi|yuan)\b/i],
];

/** A unit as compared: its letters and marks, without spaces, in lower case. */
const unitKey = (unit: string): string => unit.normalize('NFKC').replace(/\s+/g, '').toLowerCase();

/** The scale a unit names; undefined for one of no known scale. */
function scaleOf(unit: string): Scale | undefined {
  const won = WON.get(unitKey(unit));
  if (won !== undefined) return { factor: won, counts: 'won', currency: undefined };
  const counted = unit.replace(/\bexcept\b[\s\S]*/i, '');
  const scale = /\b(thousands|millions|billions)\b/i.exec(counted)?.[1]?.toLowerCase();
  const factor = scale === undefined ? undefined : COUNTED.get(scale);
  if (factor === undefined) return undefined;
  if (/\bshares?\b/i.test(counted)) return { factor, counts: 'shares', currency: undefined };
  const currency = CURRENCIES.find(([, named]) => named.test(counted))?.[0];
  return { factor, counts: 'money', currency };
}

/** Whether amounts in two scales count the same: money in one currency, or in a filing's own. */
const alike = (was: Scale, is: Scale): boolean =>
  was.counts === is.counts &&
  (was.currency === undefined || is.currency === undefined || was.currency === is.currency);

/** Whether a unit scales its amounts (`백만원`, `in millions`), as no amount per share is. */
export const scales = (unit: string): boolean => (scaleOf(unit)?.factor ?? 1) !== 1;

/** Whether two units are one: the same words, any spaces or case. */
export const sameUnit = (one: string, other: string): boolean => unitKey(one) === unitKey(other);

/**
 * How many of `current`'s unit one of `prior`'s makes: 100 from `억원` into `백만원`, 0.001
 * from thousands into millions; 1 when they are one, or when either year names none;
 * undefined when they do not convert.
 */
export function unitRatio(
  prior: string | undefined,
  current: string | undefined,
): number | undefined {
  if (prior === undefined || current === undefined || sameUnit(prior, current)) return 1;
  const was = scaleOf(prior);
  const is = scaleOf(current);
  if (was === undefined || is === undefined || !alike(was, is)) return undefined;
  return was.factor / is.factor;
}
