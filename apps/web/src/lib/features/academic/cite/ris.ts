/**
 * RIS (`.ris`) read in the browser: records from `TY  -` to `ER  -`, one
 * tag per line (two letters or a letter and a digit, two spaces, a hyphen,
 * a space, the value). Authors come one per `AU` line in either order of
 * names; the year is the first four digits of `PY`, `Y1` or `DA`. A record
 * without `ID` is keyed by what it is (`madeKey`). A record a file ends
 * without its `ER`, or that the next `TY` begins, is read as ended there.
 */
import {
  emptyReference,
  madeKey,
  pageRange,
  parsePerson,
  type Reference,
  type ReferenceType,
} from './reference.ts';

export const RIS_LIMITS = { bytes: 2 * 1024 * 1024, entries: 5000 } as const;

const TYPES: Record<string, ReferenceType> = {
  JOUR: 'article',
  JFULL: 'article',
  MGZN: 'article',
  NEWS: 'article',
  BOOK: 'book',
  EBOOK: 'book',
  CHAP: 'chapter',
  ECHAP: 'chapter',
  CONF: 'conference',
  CPAPER: 'conference',
  THES: 'thesis',
  RPRT: 'report',
  ELEC: 'web',
  WEB: 'web',
};

const LINE = /^([A-Z][A-Z0-9])\s{1,2}-\s?(.*)$/;

/** The values of each tag of one record, in order. */
type Tags = Map<string, string[]>;

function referenceOf(tags: Tags): Reference {
  const first = (...names: string[]): string =>
    names.map((name) => tags.get(name)?.[0]?.trim() ?? '').find(Boolean) ?? '';
  const all = (...names: string[]): string[] => names.flatMap((name) => tags.get(name) ?? []);
  const date = first('PY', 'Y1', 'DA');
  const start = first('SP');
  const end = first('EP');
  const authors = all('AU', 'A1').map(parsePerson);
  const year = /\d{4}/.exec(date)?.[0] ?? '';
  const reference: Reference = {
    ...emptyReference(first('ID')),
    type: TYPES[first('TY').toUpperCase()] ?? 'other',
    authors,
    editors: all('ED', 'A2', 'A3').map(parsePerson),
    title: first('TI', 'T1', 'CT', 'BT'),
    container: first('T2', 'JO', 'JF', 'JA', 'J2', 'BT'),
    year,
    volume: first('VL'),
    issue: first('IS', 'CP'),
    pages: pageRange(end && start ? `${start}-${end}` : start),
    publisher: first('PB'),
    place: first('CY', 'PP'),
    doi: first('DO'),
    url: first('UR', 'L2'),
  };
  return reference.key ? reference : { ...reference, key: madeKey(reference) };
}

/** The first line of a record. */
const RECORD = /^\s*TY {1,2}-/m;
/** The first line of a BibTeX entry. */
const ENTRY = /@\s*[A-Za-z]+\s*[{(]/;

/** Whether `text` is RIS: a record begins in it before any BibTeX entry does (one in a note is a note). */
export function looksLikeRis(text: string): boolean {
  const record = RECORD.exec(text)?.index;
  if (record === undefined) return false;
  const entry = ENTRY.exec(text)?.index;
  return entry === undefined || record < entry;
}

/** The references of a `.ris` text, in their order. */
export function parseRis(text: string): Reference[] {
  if (text.length > RIS_LIMITS.bytes) return [];
  const references: Reference[] = [];
  let tags: Tags | undefined;
  let last = '';
  const end = (): void => {
    if (tags && references.length < RIS_LIMITS.entries) references.push(referenceOf(tags));
    tags = undefined;
  };
  for (const raw of text.replace(/^\uFEFF/, '').split(/\r\n|\r|\n/)) {
    const match = LINE.exec(raw);
    if (!match) {
      // A line without a tag goes on the value before it.
      const values = tags?.get(last);
      const at = (values?.length ?? 0) - 1;
      if (values && raw.trim() && at >= 0) values[at] = `${values[at] ?? ''} ${raw.trim()}`;
      continue;
    }
    const [, tag = '', value = ''] = match;
    // A record the next begins without its ER is ended where the next begins.
    if (tag === 'TY') {
      end();
      tags = new Map();
    }
    if (!tags) continue;
    if (tag === 'ER') {
      end();
      if (references.length >= RIS_LIMITS.entries) break;
      continue;
    }
    tags.set(tag, [...(tags.get(tag) ?? []), value.trim()]);
    last = tag;
  }
  // The last record, where the file ends before its ER.
  end();
  return references;
}
