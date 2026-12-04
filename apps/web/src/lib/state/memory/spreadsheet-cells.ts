/**
 * The cells of a spreadsheet read as property values, and what a column is
 * inferred as, for the in-memory backend: the server's rules
 * (`crates/model/src/spreadsheet_import/{cells,infer}.rs`), held to the same
 * cases (`contracts/spreadsheet-vectors.json`).
 */
import type { PropertyType } from '../../logic/wire.ts';

const CHECKED = ['true', 'yes', 'y', '1', 'o', '예', '완료', '✓', '✔', 'checked'];
const UNCHECKED = ['false', 'no', 'n', '0', 'x', '아니오', '아니요', '미완료', 'unchecked'];
const TITLE_HEADERS = [
  '제목',
  '이름',
  '할 일',
  '할일',
  '카드',
  'title',
  'name',
  'task',
  'summary',
  'subject',
];
const SELECT_HEADERS = [
  '상태',
  '우선순위',
  '분류',
  '카테고리',
  '단계',
  '구분',
  'status',
  'priority',
  'stage',
  'type',
  'category',
  'state',
  'phase',
];
/** The most labels a column inferred as a select has, and the longest of them. */
export const SELECT_MAX_LABELS = 24;
export const SELECT_MAX_LABEL_CHARS = 60;

const DIGITS = /^[0-9]*$/;

export function parseCheckbox(text: string): boolean | undefined {
  const word = trimWhite(text).toLowerCase();
  if (CHECKED.includes(word)) return true;
  if (UNCHECKED.includes(word)) return false;
  return undefined;
}

function plainWhole(whole: string): string | undefined {
  if (!whole.includes(',')) return DIGITS.test(whole) ? whole : undefined;
  const [first = '', ...groups] = whole.split(',');
  if (first === '' || first.length > 3 || !DIGITS.test(first)) return undefined;
  if (groups.some((group) => group.length !== 3 || !DIGITS.test(group))) return undefined;
  return first + groups.join('');
}

/** A number as written, without its grouping commas: `1,200` is `1200`; undefined when it is none. */
export function parseNumber(text: string): string | undefined {
  const trimmed = trimWhite(text);
  const negative = trimmed.startsWith('-');
  const unsigned = negative ? trimmed.slice(1) : trimmed.replace(/^\+/, '');
  const at = unsigned.search(/[eE]/);
  const mantissa = at === -1 ? unsigned : unsigned.slice(0, at);
  const exponent = at === -1 ? undefined : unsigned.slice(at + 1);
  const dot = mantissa.indexOf('.');
  const fraction = dot === -1 ? undefined : mantissa.slice(dot + 1);
  const whole = plainWhole(dot === -1 ? mantissa : mantissa.slice(0, dot));
  if (whole === undefined) return undefined;
  if (fraction !== undefined && (fraction === '' || !DIGITS.test(fraction))) return undefined;
  if (whole === '' && fraction === undefined) return undefined;
  if (exponent !== undefined) {
    const digits = exponent.replace(/^[+-]/, '');
    if (digits === '' || !DIGITS.test(digits)) return undefined;
  }
  const value = `${negative ? '-' : ''}${whole === '' ? '0' : whole}${
    fraction === undefined ? '' : `.${fraction}`
  }${exponent === undefined ? '' : `e${exponent}`}`;
  return Number.isFinite(Number(value)) ? value : undefined;
}

function isCalendarDate(year: number, month: number, day: number): boolean {
  if (year < 1 || year > 9999 || month < 1 || month > 12 || day < 1) return false;
  const leap = (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0;
  const days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1] ?? 0;
  return day <= days;
}

/**
 * What the server takes for white space (Rust's `char::is_whitespace`, Unicode
 * `White_Space`), as a class of a regular expression: not ECMAScript's `\s`,
 * which takes U+FEFF and leaves U+0085.
 */
const WHITE =
  '\\t\\n\\v\\f\\r \\u0085\\u00a0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000';
const WHITE_ANYWHERE = new RegExp(`[${WHITE}]`, 'u');
const WHITE_AT_START = new RegExp(`^[${WHITE}]+`, 'u');
const WHITE_AT_END = new RegExp(`[${WHITE}]+$`, 'u');

/** Whether `text` has the server's white space anywhere (`char::is_whitespace`). */
export function hasWhite(text: string): boolean {
  return WHITE_ANYWHERE.test(text);
}

/** `text` without the server's white space at its start and end (`str::trim`). */
export function trimWhite(text: string): string {
  return text.replace(WHITE_AT_START, '').replace(WHITE_AT_END, '');
}

/** The hours, minutes and seconds of a time, if they are in range; seconds and their fraction may be left out. */
function timeInRange(hours: string, minutes: string, seconds: string | undefined): boolean {
  return Number(minutes) <= 59 && (seconds === undefined || Number(seconds) <= 59) && hours !== '';
}

/** A time of ISO 8601 after `T`: `14:30`, `14:30:00.5Z`, `14:30+09:00`. */
function isoTime(text: string): boolean {
  const match = /^(\d{2}):(\d{2})(?::(\d{2})(?:\.\d*)?)?(.*)$/su.exec(text);
  if (!match) return false;
  const [, hours = '', minutes = '', seconds, zone = ''] = match;
  const zoneOk =
    zone === '' ||
    zone === 'Z' ||
    zone === 'z' ||
    (/^[+-]/.test(zone) &&
      /^\d{4}$/.test(zone.slice(1).replaceAll(':', '')) &&
      Number(zone.slice(1).replaceAll(':', '').slice(0, 2)) <= 23 &&
      Number(zone.slice(1).replaceAll(':', '').slice(2)) <= 59);
  return Number(hours) <= 23 && timeInRange(hours, minutes, seconds) && zoneOk;
}

/** A time of a clock: of 24 hours, or of a half day with AM/PM after it or 오전/오후 before it. */
function clockTime(text: string): boolean {
  const lower = text.replace(/[A-Z]/g, (letter) => letter.toLowerCase());
  let [halfDay, time] = [false, lower];
  if (lower.startsWith('오전') || lower.startsWith('오후')) {
    [halfDay, time] = [true, lower.slice(2).replace(WHITE_AT_START, '')];
  } else if (lower.endsWith('am') || lower.endsWith('pm')) {
    [halfDay, time] = [true, lower.slice(0, -2).replace(WHITE_AT_END, '')];
  }
  const match = /^(\d{1,2}):(\d{2})(?::(\d{2})(?:\.\d*)?)?$/su.exec(time);
  if (!match) return false;
  const [, hours = '', minutes = '', seconds] = match;
  const hoursOk = halfDay ? Number(hours) >= 1 && Number(hours) <= 12 : Number(hours) <= 23;
  return hoursOk && timeInRange(hours, minutes, seconds);
}

/** Whether what follows a day's text is nothing, an ISO 8601 time after `T`, or a clock's time after white space. */
function trailingIsTimeOrEnd(rest: string): boolean {
  if (trimWhite(rest) === '') return true;
  if (rest.startsWith('T')) return isoTime(rest.slice(1));
  return WHITE_AT_START.test(rest) && clockTime(trimWhite(rest));
}

const SEPARATED = /^(\d{4})([-/.])( ?)(\d{1,2})(.*)$/su;
const KOREAN = new RegExp(
  `^(\\d{4})[${WHITE}]*년[${WHITE}]*(\\d{1,2})[${WHITE}]*월[${WHITE}]*(\\d{1,2})(.*)$`,
  'su',
);

/** The year, month and day of a day's text and what follows it: one separator throughout, or 년 월 일. */
function dayParts(text: string): [number, number, number, string] | undefined {
  const afterYear = text.slice(4);
  if (/^\d{4}/.test(text) && /^[년 ]/.test(afterYear) && text.includes('년')) {
    const korean = KOREAN.exec(text);
    if (!korean) return undefined;
    const [, year = '', month = '', day = '', rest = ''] = korean;
    const trimmed = rest.replace(WHITE_AT_START, '');
    return [
      Number(year),
      Number(month),
      Number(day),
      trimmed.startsWith('일') ? trimmed.slice(1) : rest,
    ];
  }
  const separated = SEPARATED.exec(text);
  if (!separated) return undefined;
  const [, year = '', separator = '', space = '', month = '', afterMonth = ''] = separated;
  if (space !== '' && separator !== '.') return undefined;
  const lead = `${separator}${space}`;
  if (!afterMonth.startsWith(lead)) return undefined;
  const dayMatch = /^(\d{1,2})(.*)$/su.exec(afterMonth.slice(lead.length));
  if (!dayMatch) return undefined;
  const [, day = '', afterDay = ''] = dayMatch;
  const rest = separator === '.' && afterDay.startsWith('.') ? afterDay.slice(1) : afterDay;
  return [Number(year), Number(month), Number(day), rest];
}

/**
 * A day as `YYYY-MM-DD`: `2026-03-05`, `2026.3.5`, `2026/03/05`, `2026. 3. 5.`,
 * `2026년 3월 5일`, one separator throughout; with an ISO 8601 time after `T`, or a
 * clock's time after white space, or nothing after it.
 */
export function parseDay(text: string): string | undefined {
  const parts = dayParts(trimWhite(text));
  if (!parts) return undefined;
  const [year, month, day, rest] = parts;
  if (!trailingIsTimeOrEnd(rest) || !isCalendarDate(year, month, day)) return undefined;
  return `${String(year).padStart(4, '0')}-${String(month).padStart(2, '0')}-${String(day).padStart(2, '0')}`;
}

export function isWebUrl(text: string): boolean {
  const trimmed = trimWhite(text);
  const lower = trimmed.toLowerCase();
  const rest = lower.startsWith('https://')
    ? lower.slice(8)
    : lower.startsWith('http://')
      ? lower.slice(7)
      : undefined;
  return rest !== undefined && rest !== '' && !WHITE_ANYWHERE.test(trimmed);
}

export function isEmailAddress(text: string): boolean {
  const trimmed = trimWhite(text);
  const at = trimmed.indexOf('@');
  if (trimmed === '' || at <= 0) return false;
  const [local, host] = [trimmed.slice(0, at), trimmed.slice(at + 1)];
  if (host.includes('@') || /[\s@<>()[\]\\,;:"]/u.test(local)) return false;
  const parts = host.split('.');
  const tld = parts.pop() ?? '';
  return (
    parts.length >= 1 &&
    parts.every((label) => label !== '' && /^[\p{L}\p{N}-]+$/u.test(label)) &&
    Array.from(tld).length >= 2 &&
    /^\p{L}+$/u.test(tld)
  );
}

/** The labels of a multi-select cell: split at `,`, `;` and line breaks, without repeats. */
export function splitChoices(text: string): string[] {
  // A set, so that a cell of thousands of choices is split in linear time.
  const choices = new Set<string>();
  for (const piece of text.split(/[,;\n]/)) {
    const choice = trimWhite(piece);
    if (choice !== '') choices.add(choice);
  }
  return [...choices];
}

function headerKey(header: string): string {
  return trimWhite(header.normalize('NFC')).toLowerCase();
}

function selectLabels(header: string, values: readonly string[]): string[] | undefined {
  const labels: string[] = [];
  for (const value of values) {
    const label = trimWhite(value);
    if (label.includes('\n') || Array.from(label).length > SELECT_MAX_LABEL_CHARS) return undefined;
    if (!labels.includes(label)) {
      if (labels.length === SELECT_MAX_LABELS) return undefined;
      labels.push(label);
    }
  }
  const repeats = labels.length < values.length;
  return repeats || SELECT_HEADERS.includes(headerKey(header)) ? labels : undefined;
}

export interface InferredKind {
  readonly propertyType: PropertyType;
  readonly options: string[];
}

/** What a column of these values (none empty) is read as. */
export function inferColumn(header: string, values: readonly string[]): InferredKind {
  const plain = (propertyType: PropertyType): InferredKind => ({ propertyType, options: [] });
  if (values.length === 0) return plain('text');
  const all = (fits: (value: string) => boolean): boolean => values.every(fits);
  if (all((value) => parseCheckbox(value) !== undefined)) return plain('checkbox');
  if (all((value) => parseDay(value) !== undefined)) return plain('date');
  if (all((value) => parseNumber(value) !== undefined)) return plain('number');
  if (all(isWebUrl)) return plain('url');
  if (all(isEmailAddress)) return plain('email');
  const options = selectLabels(header, values);
  return options ? { propertyType: 'select', options } : plain('text');
}

/** The column of the cards' titles: one named so, else the first of text, else the first with values. */
export function chooseTitleColumn(
  headers: readonly string[],
  columns: readonly (readonly string[])[],
): number | undefined {
  if (headers.length === 0 && columns.length === 0) return undefined;
  const named = headers.findIndex((header) => TITLE_HEADERS.includes(headerKey(header)));
  if (named !== -1) return named;
  // Inferred under its own header, as the column will be: one that names a select is none.
  const text = columns.findIndex(
    (values, at) =>
      values.length > 0 && inferColumn(headers[at] ?? '', values).propertyType === 'text',
  );
  if (text !== -1) return text;
  const filled = columns.findIndex((values) => values.length > 0);
  return filled === -1 ? 0 : filled;
}
