/**
 * A bibliographic reference as the citation formatter holds it, whatever
 * file it came from (`.bib`: bibtex.ts, `.ris`: ris.ts), and the reading of
 * personal names in both scripts: "Kim, Chulsoo", "Chulsoo Kim", "김철수"
 * (the family name its first syllable, or the first two of a two-syllable
 * family name such as 남궁), "김, 철수", and "{World Bank}" kept whole; a
 * suffix in BibTeX's place ("King, Jr., Martin L.") or RIS's ("Smith, John,
 * III"), and a particle with the family name ("Ludwig van Beethoven").
 */

export type ReferenceType =
  'article' | 'book' | 'chapter' | 'conference' | 'thesis' | 'report' | 'web' | 'other';

export interface Person {
  family: string;
  given: string;
  /** "Jr.", "III": written after the name. */
  suffix?: string;
  /** A name kept as written: an organization. */
  literal?: boolean;
}

export interface Reference {
  /** The citation key (BibTeX's, RIS's `ID`, or one made up). */
  key: string;
  type: ReferenceType;
  authors: Person[];
  editors: Person[];
  title: string;
  /** The journal, the book a chapter is in, the proceedings. */
  container: string;
  year: string;
  volume: string;
  issue: string;
  pages: string;
  publisher: string;
  place: string;
  doi: string;
  url: string;
}

export const emptyReference = (key: string): Reference => ({
  key,
  type: 'other',
  authors: [],
  editors: [],
  title: '',
  container: '',
  year: '',
  volume: '',
  issue: '',
  pages: '',
  publisher: '',
  place: '',
  doi: '',
  url: '',
});

const HANGUL = /[\u1100-\u11ff\u3130-\u318f\uac00-\ud7af]/;

/** Whether `text` has Hangul in it. */
export const hasHangul = (text: string): boolean => HANGUL.test(text);

/** The types whose editors stand in for authors they lack: not a chapter's, which are its book's. */
const EDITED: ReadonlySet<ReferenceType> = new Set(['book', 'report', 'thesis', 'web', 'other']);

/** Whether a reference is named by its editors: an edited book, with no author of its own. */
export const byEditors = (reference: Reference): boolean =>
  reference.authors.length === 0 && reference.editors.length > 0 && EDITED.has(reference.type);

/** Who a reference is by, as it is cited, sorted and lettered: its authors, or an edited book's editors. */
export const creatorsOf = (reference: Reference): Person[] =>
  byEditors(reference) ? reference.editors : reference.authors;

/** Whether a reference is a Korean-language one: its title or its first author in Hangul. */
export const isKorean = (reference: Reference): boolean =>
  hasHangul(reference.title) || hasHangul(creatorsOf(reference)[0]?.family ?? '');

/** Family names of two syllables; any other Korean family name is one. */
const TWO_SYLLABLE_FAMILIES = new Set([
  '남궁',
  '제갈',
  '선우',
  '독고',
  '황보',
  '사공',
  '서문',
  '동방',
  '어금',
  '망절',
  '소봉',
]);

/** "Jr.", "Sr.", "II" … "X", "3rd": what is written after a name, not a given name. */
const SUFFIX = /^(?:jr|sr|jnr|snr)\.?$|^(?:ii|iii|iv|vi{0,3}|ix|x)$|^\d+(?:st|nd|rd|th)$/i;

/** The parts of a name between commas outside braces. */
function commaParts(text: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let current = '';
  for (const char of text) {
    if (char === '{') depth += 1;
    if (char === '}') depth -= 1;
    if (char === ',' && depth === 0) {
      parts.push(current.trim());
      current = '';
    } else current += char;
  }
  parts.push(current.trim());
  return parts;
}

/** A name with commas: "Last, First", BibTeX's "Last, Jr, First", or RIS's "Last, First, Jr". */
function withCommas(parts: readonly string[]): Person {
  const [family = '', second = '', ...rest] = parts;
  if (rest.length === 0) return { family, given: second };
  const third = rest.join(' ');
  // Whichever of the two is a suffix; BibTeX's order where neither says.
  const [given, suffix] =
    SUFFIX.test(third) && !SUFFIX.test(second) ? [second, third] : [third, second];
  return suffix ? { family, given, suffix } : { family, given };
}

/** "First von Last Jr.": a particle (a word in lower case, as BibTeX reads it) goes with the family name. */
function withoutCommas(text: string): Person {
  const words = text.split(' ');
  const last = words.at(-1) ?? '';
  const suffix = words.length > 2 && SUFFIX.test(last) ? words.pop() : undefined;
  const particle = words.findIndex(
    (word, at) => at > 0 && at < words.length - 1 && /^\p{Ll}/u.test(word),
  );
  const split = particle === -1 ? words.length - 1 : particle;
  const person = { family: words.slice(split).join(' '), given: words.slice(0, split).join(' ') };
  return suffix ? { ...person, suffix } : person;
}

/** One personal name as written. */
export function parsePerson(raw: string): Person {
  const text = raw.trim().replace(/\s+/g, ' ');
  if (/^\{.*\}$/.test(text)) return { family: text.slice(1, -1).trim(), given: '', literal: true };
  const parts = commaParts(text);
  if (parts.length > 1) return withCommas(parts);
  if (hasHangul(text) && !text.includes(' ')) {
    const size = text.length >= 3 && TWO_SYLLABLE_FAMILIES.has(text.slice(0, 2)) ? 2 : 1;
    return { family: text.slice(0, size), given: text.slice(size) };
  }
  if (hasHangul(text)) {
    // "김 철수": the family name first, as Korean writes it.
    const [family = '', ...given] = text.split(' ');
    return { family, given: given.join('') };
  }
  return withoutCommas(text);
}

/** A list of names joined by " and " (BibTeX), outside braces. */
export function parsePeople(raw: string): Person[] {
  const names: string[] = [];
  let depth = 0;
  let current = '';
  const words = raw.split(/(\s+and\s+|[{}])/i);
  for (const part of words) {
    if (part === '{') depth += 1;
    if (part === '}') depth -= 1;
    if (depth === 0 && /^\s+and\s+$/i.test(part)) {
      names.push(current);
      current = '';
    } else current += part;
  }
  names.push(current);
  return names.filter((name) => name.trim() !== '').map(parsePerson);
}

/** ", Jr.": a name's suffix as it follows the name, or nothing. */
export const suffixOf = (person: Person): string => (person.suffix ? `, ${person.suffix}` : '');

/** The full name, as Korean writes it ("김철수") or as English does, family last ("Chulsoo Kim"). */
export function fullName(person: Person): string {
  if (person.literal || !person.given) return `${person.family}${suffixOf(person)}`;
  if (hasHangul(person.family)) return `${person.family}${person.given}`;
  return `${person.given} ${person.family}${suffixOf(person)}`;
}

/** Initials written close together ("J.P.", and "J.P" where the last stop is left off): each its own, as "J. P.". */
const COMPACT = /^(?:\p{L}\.)+\p{L}\.?$/u;

/** The initial of one part of a given name: "Chul" → "C.", "J." as it is, "J.P." → "J. P.". */
function initialOf(part: string): string {
  if (COMPACT.test(part)) {
    return Array.from(part.matchAll(/\p{L}/gu), ([letter]) => `${letter.toUpperCase()}.`).join(' ');
  }
  return part.endsWith('.') && part.length <= 3 ? part : `${part.charAt(0).toUpperCase()}.`;
}

/** The initials of the given names: "Chul-Soo Ji" → "C.-S. J.", "J.P." → "J. P.". */
export function initials(given: string): string {
  return given
    .split(/\s+/)
    .filter(Boolean)
    .map((word) => word.split('-').map(initialOf).join('-'))
    .join(' ');
}

/** Pages with an en dash between the first and the last: "123--145" → "123–145". */
export const pageRange = (pages: string): string =>
  pages.trim().replace(/\s*-{1,2}\s*|\s*–\s*/g, '–');

/** FNV-1a's 32-bit hash of `text`, in base 36. */
function fingerprint(text: string): string {
  let hash = 0x811c9dc5;
  for (let at = 0; at < text.length; at += 1) {
    hash ^= text.charCodeAt(at);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(36);
}

/**
 * A key for a reference its file named none for (an RIS record without
 * `ID`): its first author's family name and its year, then a fingerprint of
 * what it is, its identifiers too (DOI, address, volume and number), so the
 * same work read again is the same reference, two works all but never share
 * a key, whichever file or place they came from, and two reports of one
 * title and year at two addresses (a bank's June and December issues) stay
 * two.
 */
export function madeKey(reference: Reference): string {
  const lead = (reference.authors[0]?.family ?? 'ref').replace(/\s+/g, '');
  const insensitive = [
    reference.authors.map(fullName).join(';'),
    reference.year,
    reference.title,
    reference.container,
    reference.volume,
    reference.issue,
    reference.pages,
    reference.doi.trim(),
  ].map((text) => text.normalize('NFC').toLowerCase());
  const what = [...insensitive, addressKey(reference.url)].join('\u0000');
  return `${lead}${reference.year}-${fingerprint(what)}`;
}

/**
 * An address as it is told from another: its scheme and its host in lower
 * case (those are the same in any case), its path, query and fragment as
 * written (`/Report` and `/report` are two pages). Text that is no address
 * is kept as written.
 */
function addressKey(url: string): string {
  const text = url.trim().normalize('NFC');
  const parts = /^([a-z][a-z0-9+.-]*:\/\/[^/?#]*)(.*)$/i.exec(text);
  return parts ? `${(parts[1] ?? '').toLowerCase()}${parts[2] ?? ''}` : text;
}

/** A DOI as an address. */
export function doiAddress(doi: string): string {
  const bare = doi.trim().replace(/^(?:https?:\/\/(?:dx\.)?doi\.org\/|doi:\s*)/i, '');
  return bare ? `https://doi.org/${bare}` : '';
}
