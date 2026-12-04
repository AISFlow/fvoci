/**
 * Amounts as filings write them, read and written again without the
 * reader's locale: `1,234`, `1,234.5`, `$ 1,284.6`, `₩1,234`, a small one
 * (`0`, `85`), a negative in parentheses `(1,234)` (its percent or unit
 * inside them or after: `(12.5%)`, `(1,234원)`, `(1,234)백만원`), after a
 * triangle `△1,234` (as Korean statements write it) or a minus, a dash alone
 * for nothing (`-`, `—`), a percentage, an amount in a unit of its own
 * (`500억원`). Parentheses close or there is no amount. A list of numbers
 * (`5, 14`) is the notes a cell refers to, and a year (`2026`) is none
 * unless its column is one of amounts (figures.ts reads a table's columns).
 */

/** An amount read from a cell. */
export interface Amount {
  value: number;
  /** The digits after its point. */
  decimals: number;
  percent: boolean;
  /** The unit written in the cell: `%`, `원`, `천원`, `백만원`, `억원`… */
  suffix?: string;
}

const DASHES = /^[-–—−]$/;
/** A unit written after an amount: a percent, or won in their thousands, millions… */
const SUFFIX = /\s*(%|천원|백만원|십억원|억원|조원|원)$/;
/** A currency written before an amount. */
const CURRENCY = /^(?:US\$|[$₩€£¥]|KRW|USD)\s*/i;
/** A sign that makes an amount negative: a triangle, a minus, a dash. */
const SIGN = /^[△▲−–-]\s*/;
const NUMBER = /^(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d+))?$/;
/** A cell that is the numbers of the notes it refers to: `5,6`, `3, 12`. */
const NOTE_NUMBERS = /^\d{1,2}(?:\s*,\s*\d{1,2})+$/;
const YEAR = /^(?:19|20)\d{2}$/;
/** No cell longer holds an amount: and no pattern is tried on a long run of spaces. */
const LONGEST_AMOUNT = 40;

/** An amount's text taken apart from the outside in: what is left, and what was taken. */
interface Read {
  rest: string;
  suffix: string | undefined;
  negative: boolean;
}

/** `read` without its unit at the end, when it has one and none was taken. */
function withoutSuffix(read: Read): Read {
  if (read.suffix !== undefined) return read;
  const found = SUFFIX.exec(read.rest);
  return found ? { ...read, rest: read.rest.slice(0, found.index), suffix: found[1] } : read;
}

/** `read` without a currency at its start. */
const withoutCurrency = (read: Read): Read => ({ ...read, rest: read.rest.replace(CURRENCY, '') });

/** `read` without the parentheses around it (a negative); undefined when they do not close. */
function withoutParentheses(read: Read): Read | undefined {
  const opens = read.rest.startsWith('(');
  if (opens !== read.rest.endsWith(')')) return undefined;
  if (!opens) return read;
  return { ...read, rest: read.rest.slice(1, -1).trim(), negative: true };
}

/** `read` without a sign at its start: negative once, a sign inside parentheses too (`(△1,234)`). */
function withoutSign(read: Read): Read {
  const found = SIGN.exec(read.rest);
  return found ? { ...read, rest: read.rest.slice(found[0].length), negative: true } : read;
}

/**
 * The amount a cell holds; undefined for a cell that holds none, parentheses that do not
 * close, the numbers of notes, or a year outside a column of amounts (`inAmounts`).
 */
export function amountOf(cell: string, inAmounts = false): Amount | undefined {
  const text = cell.trim();
  if (text.length > LONGEST_AMOUNT) return undefined;
  if (DASHES.test(text)) return { value: 0, decimals: 0, percent: false };
  if (NOTE_NUMBERS.test(text) || (!inAmounts && YEAR.test(text))) return undefined;
  const outer = withoutParentheses(
    withoutCurrency(withoutSuffix({ rest: text, suffix: undefined, negative: false })),
  );
  const signed = outer && withoutSign(withoutCurrency(withoutSuffix(outer)));
  const read = signed && withoutCurrency(signed);
  const found = read && NUMBER.exec(read.rest);
  if (!read || !found) return undefined;
  const digits = (found[1] ?? '').replaceAll(',', '');
  const fraction = found[2] ?? '';
  const magnitude = Number(`${digits}${fraction ? `.${fraction}` : ''}`);
  if (!Number.isFinite(magnitude)) return undefined;
  const amount: Amount = {
    value: read.negative ? -magnitude : magnitude,
    decimals: fraction.length,
    percent: read.suffix === '%',
  };
  if (read.suffix !== undefined) amount.suffix = read.suffix;
  return amount;
}

/** `value` with its thousands parted by commas, `decimals` digits after the point. */
export function formatAmount(value: number, decimals: number): string {
  const fixed = Math.abs(value).toFixed(Math.min(decimals, 6));
  const [whole = '0', fraction] = fixed.split('.');
  const grouped = whole.replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  const sign = value < 0 && Number(fixed) !== 0 ? '-' : '';
  return `${sign}${grouped}${fraction ? `.${fraction}` : ''}`;
}

/** A change with its sign: `+12.5`, `-3`, `0`. */
export function formatChange(value: number, decimals: number): string {
  const text = formatAmount(value, decimals);
  return value > 0 && Number(Math.abs(value).toFixed(Math.min(decimals, 6))) !== 0
    ? `+${text}`
    : text;
}

/** The change in percent of `before`, one digit after the point; undefined from nothing. */
export function percentChange(before: number, after: number): number | undefined {
  if (before === 0) return undefined;
  return ((after - before) / Math.abs(before)) * 100;
}
