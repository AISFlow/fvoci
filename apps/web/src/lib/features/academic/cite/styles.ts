/**
 * One reference written out in APA 7th or in the KCI style (format.ts says
 * what each looks like), as runs of plain and italic text.
 */
import {
  byEditors,
  creatorsOf,
  doiAddress,
  fullName,
  hasHangul,
  initials,
  isKorean,
  suffixOf,
  type Person,
  type Reference,
} from './reference.ts';

export type CitationStyle = 'apa' | 'kci';

/** What stands for the year of a work that has none (formatted alike in both styles). */
export const UNDATED = 'n.d.';

export interface Segment {
  text: string;
  italic?: boolean;
  /** The address the text is, where it is one: a link to it. */
  href?: string;
}

const plain = (text: string): Segment => ({ text });
const italic = (text: string): Segment => ({ text, italic: true });

/** `text` ended with a full stop, unless it already ends with one or a question or exclamation mark. */
const sentence = (text: string): string =>
  /[.?!]$/.test(text.trim()) ? text.trim() : `${text.trim()}.`;

const hangulName = (person: Person): boolean => hasHangul(person.family);

/** "Kim, C.-S." (APA), "King, M. L., Jr.", or the full name of a Korean or a literal name. */
function apaPerson(person: Person): string {
  if (person.literal || hangulName(person) || !person.given) return fullName(person);
  return `${person.family}, ${initials(person.given)}${suffixOf(person)}`;
}

/** APA's list of authors: "A", "A, & B", "A, B, & C", the first 19 … the last past 20. */
export function apaAuthors(people: readonly Person[]): string {
  const names = people.map(apaPerson);
  if (people.some(hangulName)) return names.join(', ');
  if (names.length <= 1) return names[0] ?? '';
  if (names.length > 20) return `${names.slice(0, 19).join(', ')}, . . . ${names.at(-1) ?? ''}`;
  return `${names.slice(0, -1).join(', ')}, & ${names.at(-1) ?? ''}`;
}

/** Editors as APA puts them in a chapter: "C. Kim & Y. Lee (Eds.)". */
function apaEditors(people: readonly Person[]): string {
  const names = people.map((person) =>
    person.literal || hangulName(person) || !person.given
      ? fullName(person)
      : `${initials(person.given)} ${person.family}${suffixOf(person)}`,
  );
  const joined =
    names.length <= 2
      ? names.join(' & ')
      : `${names.slice(0, -1).join(', ')}, & ${names.at(-1) ?? ''}`;
  return `${joined} (${people.length > 1 ? 'Eds.' : 'Ed.'})`;
}

/** "Kim, C., Y. Lee, and J. Park" (KCI, English); Korean names in full, comma-separated. */
export function kciAuthors(people: readonly Person[]): string {
  if (people.some(hangulName)) return people.map(fullName).join(', ');
  const names = people.map((person, index) => {
    if (person.literal || !person.given) return fullName(person);
    return index === 0
      ? `${person.family}, ${initials(person.given)}${suffixOf(person)}`
      : `${initials(person.given)} ${person.family}${suffixOf(person)}`;
  });
  if (names.length <= 1) return names[0] ?? '';
  if (names.length === 2) return `${names[0] ?? ''} and ${names[1] ?? ''}`;
  return `${names.slice(0, -1).join(', ')}, and ${names.at(-1) ?? ''}`;
}

/** The address a reference ends with, its DOI or else its URL: the text itself, and a link to it. */
const address = (reference: Reference): Segment[] => {
  const link = doiAddress(reference.doi) || reference.url.trim();
  return link ? [plain(' '), { text: link, href: link }] : [];
};

/** " (Ed.)", " (Eds.)": what follows the editors of an edited book in an author's place. */
const editedBy = (reference: Reference, one: string, more: string): string =>
  byEditors(reference) ? ` (${reference.editors.length > 1 ? more : one})` : '';

function apaSegments(reference: Reference, year: string): Segment[] {
  const people = apaAuthors(creatorsOf(reference));
  // "Kim, C. (Ed.)." for an edited book, its editors in the authors' place (APA 7th, 10.2).
  const authors =
    people && byEditors(reference) ? `${people}${editedBy(reference, 'Ed.', 'Eds.')}.` : people;
  const when = `(${year || UNDATED}).`;
  // With no author the title takes the author's place, the date after it (APA 7th, 9.12).
  const lead = authors ? [plain(`${authors} ${when} `)] : [];
  const dated = authors ? '' : ` ${when}`;
  const pages = reference.pages;
  switch (reference.type) {
    case 'article': {
      const issue = reference.issue ? `(${reference.issue})` : '';
      return [
        ...lead,
        plain(`${sentence(reference.title)}${dated} `),
        italic(reference.container),
        ...(reference.volume ? [plain(', '), italic(reference.volume)] : []),
        plain(`${issue}${pages ? `, ${pages}` : ''}.`),
        ...address(reference),
      ];
    }
    case 'chapter':
    case 'conference': {
      const editors = reference.editors.length > 0 ? `${apaEditors(reference.editors)}, ` : '';
      return [
        ...lead,
        plain(`${sentence(reference.title)}${dated} In ${editors}`),
        italic(reference.container),
        plain(
          `${pages ? ` (pp. ${pages})` : ''}.${reference.publisher ? ` ${sentence(reference.publisher)}` : ''}`,
        ),
        ...address(reference),
      ];
    }
    default:
      return [
        ...lead,
        italic(sentence(reference.title)),
        plain(`${dated}${reference.publisher ? ` ${sentence(reference.publisher)}` : ''}`),
        ...address(reference),
      ];
  }
}

function kciSegments(reference: Reference, year: string): Segment[] {
  const korean = isKorean(reference);
  const edited = korean ? (byEditors(reference) ? '(편)' : '') : editedBy(reference, 'ed.', 'eds.');
  const lead = `${kciAuthors(creatorsOf(reference))}${edited}(${year || UNDATED}), `;
  const pages = reference.pages.replace(/–/g, '-');
  const source = (text: string): Segment => (korean ? plain(text) : italic(text));
  const published = [reference.place, reference.publisher].filter(Boolean).join(': ');
  switch (reference.type) {
    case 'article': {
      const volume = `${reference.volume}${reference.issue ? `(${reference.issue})` : ''}`;
      return [
        plain(`${lead}"${reference.title.trim()}," `),
        source(reference.container),
        plain(`${volume ? `, ${volume}` : ''}${pages ? `, ${pages}` : ''}.`),
        ...address(reference),
      ];
    }
    case 'chapter':
    case 'conference': {
      const editors =
        reference.editors.length > 0
          ? `${kciAuthors(reference.editors)}${korean ? '(편)' : ' (ed.)'}, `
          : '';
      return [
        plain(`${lead}"${reference.title.trim()}," ${korean ? '' : 'in '}${editors}`),
        source(reference.container),
        plain(
          `${published ? `, ${published}` : ''}${pages ? `, ${korean ? '' : 'pp. '}${pages}` : ''}.`,
        ),
        ...address(reference),
      ];
    }
    default:
      return [
        plain(lead),
        source(reference.title.trim()),
        plain(`${published ? `, ${published}` : ''}.`),
        ...address(reference),
      ];
  }
}

/** One reference in `style`, printed with `year` (which may carry a letter). */
export function referenceSegments(
  reference: Reference,
  style: CitationStyle,
  year: string,
): Segment[] {
  const segments = style === 'apa' ? apaSegments(reference, year) : kciSegments(reference, year);
  return segments.filter((segment) => segment.text !== '');
}
