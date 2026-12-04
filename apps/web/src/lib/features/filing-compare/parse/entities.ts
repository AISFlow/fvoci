/**
 * The character references of HTML and XML text (`&amp;`, `&#44032;`,
 * `&#xAC00;`) as the characters they stand for: the five of XML, the named
 * ones filings write most, and every number. A number that names no
 * character (none past U+10FFFF, no half of a surrogate pair, no control
 * character) and a name not known here are left as they were written.
 */

const NAMED: Readonly<Record<string, string>> = {
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  nbsp: ' ',
  ensp: ' ',
  emsp: ' ',
  thinsp: ' ',
  middot: '·',
  bull: '•',
  ndash: '–',
  mdash: '—',
  minus: '−',
  lsquo: '‘',
  rsquo: '’',
  ldquo: '“',
  rdquo: '”',
  laquo: '«',
  raquo: '»',
  hellip: '…',
  copy: '©',
  reg: '®',
  trade: '™',
  times: '×',
  divide: '÷',
  plusmn: '±',
  deg: '°',
  sect: '§',
  para: '¶',
  cent: '¢',
  pound: '£',
  yen: '¥',
  euro: '€',
  won: '₩',
  percnt: '%',
};

/** Whether a code point is a character text may hold. */
function isCharacter(code: number): boolean {
  if (!Number.isInteger(code) || code < 0x20 || code > 0x10ffff) {
    return code === 0x9 || code === 0xa || code === 0xd;
  }
  if (code >= 0x7f && code <= 0x9f) return false;
  return code < 0xd800 || code > 0xdfff;
}

/** The character a reference names, without its `&` and `;`; undefined when it names none. */
export function referenced(name: string): string | undefined {
  if (name.startsWith('#')) {
    const hex = name[1] === 'x' || name[1] === 'X';
    const digits = name.slice(hex ? 2 : 1);
    if (!(hex ? /^[0-9a-f]{1,6}$/i : /^\d{1,7}$/).test(digits)) return undefined;
    const code = Number.parseInt(digits, hex ? 16 : 10);
    return isCharacter(code) ? String.fromCodePoint(code) : undefined;
  }
  // Only the names written here: never one an object has of its own (`constructor`).
  const key = name.toLowerCase();
  return Object.hasOwn(NAMED, key) ? NAMED[key] : undefined;
}

/** `text` with its character references read. */
export function decodeEntities(text: string): string {
  if (!text.includes('&')) return text;
  return text.replace(/&(#?[0-9a-z]{1,10});/gi, (whole, name: string) => referenced(name) ?? whole);
}
