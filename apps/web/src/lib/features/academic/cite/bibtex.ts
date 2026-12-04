/**
 * BibTeX (`.bib`) read in the browser: `@type{key, field = value, …}` with
 * values in braces (nested), in quotes, bare numbers or `@string` macros,
 * joined with `#`; `@comment`, `@preamble` and text between entries are
 * passed over. Braces that only protect case are dropped, the common TeX
 * accents (on a dotless ı and ȷ too: `{\'\i}` as Google Scholar writes í),
 * letters (`\ss`, `\O`, `\ae`) and escapes become their characters, and
 * `--` in pages an en dash.
 */
import {
  emptyReference,
  madeKey,
  pageRange,
  parsePeople,
  type Reference,
  type ReferenceType,
} from './reference.ts';

export const BIB_LIMITS = { bytes: 2 * 1024 * 1024, entries: 5000 } as const;

const MONTHS = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];

const TYPES: Record<string, ReferenceType> = {
  article: 'article',
  book: 'book',
  inbook: 'chapter',
  incollection: 'chapter',
  inproceedings: 'conference',
  conference: 'conference',
  phdthesis: 'thesis',
  mastersthesis: 'thesis',
  thesis: 'thesis',
  techreport: 'report',
  report: 'report',
  online: 'web',
  misc: 'other',
};

const ACCENTS: Record<string, string> = {
  "'": '\u0301',
  '`': '\u0300',
  '^': '\u0302',
  '"': '\u0308',
  '~': '\u0303',
  '=': '\u0304',
  '.': '\u0307',
  c: '\u0327',
  v: '\u030c',
  u: '\u0306',
  H: '\u030b',
};

/** TeX's letters that are commands: `\ss` ß, `\O` Ø, `\ae` æ … (the longer first). */
const LETTERS: Record<string, string> = {
  ss: 'ß',
  ae: 'æ',
  AE: 'Æ',
  oe: 'œ',
  OE: 'Œ',
  aa: 'å',
  AA: 'Å',
  o: 'ø',
  O: 'Ø',
  l: 'ł',
  L: 'Ł',
  i: 'ı',
  j: 'ȷ',
};

/** TeX's accents, escapes and dashes as characters, and the braces that protect case gone. */
export function untex(value: string): string {
  return value
    .replace(
      // An accent on a dotless i or j is an accent on i or j: `\'\i` is í.
      /\\([`'^"~=.uvH])\s*\{?\\([ij])(?![A-Za-z])\s*\}?/g,
      (_, accent: string, letter: string) => `${letter}${ACCENTS[accent] ?? ''}`,
    )
    .replace(
      /\\(ss|ae|AE|oe|OE|aa|AA|o|O|l|L|i|j)(?![A-Za-z])\s*/g,
      (_, name: string) => LETTERS[name] ?? name,
    )
    .replace(
      /\\([`'^"~=.])\s*\{?([A-Za-z])\}?/g,
      (_, accent: string, letter: string) => `${letter}${ACCENTS[accent] ?? ''}`,
    )
    .replace(
      /\\([cvuH])\s*\{([A-Za-z])\}/g,
      (_, accent: string, letter: string) => `${letter}${ACCENTS[accent] ?? ''}`,
    )
    .replace(/\\([&%$#_{}])/g, '$1')
    .replace(/\\(?:textendash|textemdash)\b\s*/g, (match) => (match.includes('em') ? '—' : '–'))
    .replace(/---/g, '—')
    .replace(/--/g, '–')
    .replace(/~/g, '\u00a0')
    .replace(/[{}]/g, '')
    .replace(/\s+/g, ' ')
    .normalize('NFC')
    .trim();
}

/** Reads text from `at`: a braced or quoted value, with its end. */
function delimited(text: string, at: number): [string, number] {
  const open = text[at];
  let depth = 0;
  // In an entry in parentheses, a quoted value may hold a parenthesis of its own.
  let quoted = false;
  for (let index = at; index < text.length; index += 1) {
    const char = text[index];
    if (char === '\\') {
      index += 1;
      continue;
    }
    if (open === '(') {
      if (char === '"' && depth === 0) quoted = !quoted;
      else if (char === '{') depth += 1;
      else if (char === '}') depth -= 1;
      else if (char === ')' && depth === 0 && !quoted)
        return [text.slice(at + 1, index), index + 1];
    } else if (open === '{') {
      if (char === '{') depth += 1;
      if (char === '}' && --depth === 0) return [text.slice(at + 1, index), index + 1];
    } else if (index > at && char === '"' && depth === 0) {
      return [text.slice(at + 1, index), index + 1];
    } else if (char === '{') depth += 1;
    else if (char === '}') depth -= 1;
  }
  return [text.slice(at + 1), text.length];
}

const skipSpace = (text: string, at: number): number => {
  while (at < text.length && /\s/.test(text[at] ?? '')) at += 1;
  return at;
};

/** A value: parts joined by `#`, each braced, quoted, a number or a macro. Gives the value and its end. */
function value(text: string, from: number, macros: Map<string, string>): [string, number] {
  let at = from;
  let out = '';
  for (;;) {
    at = skipSpace(text, at);
    const char = text[at];
    if (char === '{' || char === '"') {
      const [part, end] = delimited(text, at);
      out += part;
      at = end;
    } else {
      const word = /^[^\s,#}]+/.exec(text.slice(at))?.[0] ?? '';
      out += macros.get(word.toLowerCase()) ?? word;
      at += word.length;
    }
    at = skipSpace(text, at);
    if (text[at] !== '#') return [out, at];
    at += 1;
  }
}

/** The fields of an entry's body (after its key), by lower-case name. */
function fields(body: string, macros: Map<string, string>): Map<string, string> {
  const found = new Map<string, string>();
  let at = 0;
  while (at < body.length) {
    const match = /^\s*,?\s*([A-Za-z][\w-]*)\s*=/.exec(body.slice(at));
    if (!match) break;
    const [read, end] = value(body, at + match[0].length, macros);
    found.set((match[1] ?? '').toLowerCase(), read);
    at = end;
  }
  return found;
}

function referenceOf(type: string, key: string, raw: Map<string, string>): Reference {
  const get = (...names: string[]): string =>
    untex(names.map((name) => raw.get(name) ?? '').find(Boolean) ?? '');
  const address = (name: string): string =>
    (raw.get(name) ?? '')
      .replace(/[{}]/g, '')
      .replace(/\\([_%&#])/g, '$1')
      .trim();
  const date = get('year', 'date');
  return {
    ...emptyReference(key),
    type: TYPES[type] ?? 'other',
    authors: parsePeople(raw.get('author') ?? '').map((person) => ({
      ...person,
      family: untex(person.family),
      given: untex(person.given),
    })),
    editors: parsePeople(raw.get('editor') ?? '').map((person) => ({
      ...person,
      family: untex(person.family),
      given: untex(person.given),
    })),
    title: get('title'),
    container: get('journal', 'journaltitle', 'booktitle'),
    year: /\d{4}/.exec(date)?.[0] ?? date,
    volume: get('volume'),
    issue: get('number', 'issue'),
    pages: pageRange(get('pages')),
    publisher: get('publisher', 'school', 'institution', 'organization'),
    place: get('address', 'location'),
    doi: address('doi'),
    url: address('url'),
  };
}

/** The references of a `.bib` text, in their order. */
export function parseBibtex(text: string): Reference[] {
  if (text.length > BIB_LIMITS.bytes) return [];
  const macros = new Map(MONTHS.map((month, index) => [month, String(index + 1)]));
  const references: Reference[] = [];
  const entry = /@\s*([A-Za-z]+)\s*([{(])/g;
  for (let match = entry.exec(text); match; match = entry.exec(text)) {
    const type = (match[1] ?? '').toLowerCase();
    const openAt = match.index + match[0].length - 1;
    const [inside, end] = delimited(text, openAt);
    entry.lastIndex = end;
    if (type === 'comment' || type === 'preamble') continue;
    if (type === 'string') {
      for (const [name, read] of fields(inside, macros)) macros.set(name, read);
      continue;
    }
    const comma = inside.indexOf(',');
    const key = (comma === -1 ? inside : inside.slice(0, comma)).trim();
    const read = referenceOf(
      type,
      key,
      fields(comma === -1 ? '' : inside.slice(comma + 1), macros),
    );
    references.push(read.key ? read : { ...read, key: madeKey(read) });
    if (references.length >= BIB_LIMITS.entries) break;
  }
  return references;
}
