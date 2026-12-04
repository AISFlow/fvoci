/**
 * References formatted in two styles, as runs of text some of which are
 * italic (`Segment`), and the citations in the text that point at them.
 *
 * - APA 7th: "Kim, C., & Lee, Y. (2025). Title. *Journal*, *12*(3), 45–67.
 *   https://doi.org/…", cited "(Kim & Lee, 2025)", "(Kim et al., 2025)".
 *   Korean sources keep their authors' full names, comma-separated:
 *   "김철수, 이영희 (2025)", cited "(김철수, 이영희, 2025)", "(김철수 외, 2025)".
 * - KCI (Korean business and accounting journals, Korean and English sources
 *   mixed): "김철수, 이영희(2025), "제목," 경영학연구, 54(2), 123-145." and
 *   "Kim, C. and Y. Lee(2025), "Title," *Journal*, 63(1), 1-40.", cited
 *   "김철수·이영희(2025)", "김철수 외(2025)", "Kim and Lee(2025)".
 *
 * In both lists Korean sources come first, in Korean order, then the rest
 * alphabetically; one author's works of one year are told apart by letters
 * (2025a, 2025b, past z 2025aa), in the list and in the citations alike. An
 * edited book with no author is by its editors, here as everywhere.
 *
 * A reference list goes into a body as paragraphs whose address is a link
 * to itself, never through Markdown: a DOI keeps its `_`, `*`, `<` and `#`.
 */
import type { DocMark, DocNode } from '$lib/editor/schema.ts';
import { isAllowedHref } from '$lib/editor/schema-rules.ts';

import {
  creatorsOf,
  fullName,
  hasHangul,
  isKorean,
  type Person,
  type Reference,
} from './reference.ts';
import { referenceSegments, UNDATED, type CitationStyle, type Segment } from './styles.ts';

export type { CitationStyle, Segment };

/** The family name, or the whole of a literal name. */
const familyOf = (person: Person): string =>
  person.literal ? person.family : person.family || fullName(person);

/** Whether a person's name is written in Hangul. */
export const isHangulName = (person: Person): boolean => hasHangul(person.family);

/**
 * The year a reference is told apart by: none where it has none, whether the
 * year is left out or written "n.d." (as the exports of reference managers do,
 * in any case), so that the two are one kind of work.
 */
function yearOf(reference: Reference): string {
  const year = reference.year.trim();
  return year.toLowerCase() === UNDATED ? '' : year;
}

/** What a reference is sorted by: its first author, family name first (or its title), year, title. */
function sortKey(reference: Reference): string {
  const first = creatorsOf(reference)[0];
  const name = first ? `${first.family} ${first.given}` : reference.title;
  return [name, yearOf(reference), reference.title].join('\u0000');
}

/** Korean sources first in Korean order, then the others alphabetically. */
export function sortReferences(references: readonly Reference[]): Reference[] {
  return [...references].sort((a, b) => {
    const korean = Number(isKorean(b)) - Number(isKorean(a));
    if (korean !== 0) return korean;
    return sortKey(a).localeCompare(sortKey(b), isKorean(a) ? 'ko' : 'en');
  });
}

/** The letters of the work at `index` (from 0) of one author's year: a … z, then aa, ab … az, ba …. */
export function yearLetters(index: number): string {
  let letters = '';
  for (let rest = index + 1; rest > 0; rest = Math.floor((rest - 1) / 26)) {
    letters = String.fromCharCode(97 + ((rest - 1) % 26)) + letters;
  }
  return letters;
}

/**
 * The year each reference is printed with: letters added where one author
 * list has two works of a year, and where it has two with none (`n.d.-a`,
 * `n.d.-b`). The citations in the text and the reference list both read it.
 */
export function yearLabels(references: readonly Reference[]): Map<string, string> {
  const groups = new Map<string, Reference[]>();
  for (const reference of sortReferences(references)) {
    const signature = `${creatorsOf(reference).map(fullName).join('|')}\u0000${yearOf(reference)}`;
    groups.set(signature, [...(groups.get(signature) ?? []), reference]);
  }
  const labels = new Map<string, string>();
  for (const group of groups.values()) {
    group.forEach((reference, index) => {
      const year = yearOf(reference);
      const when = year || UNDATED;
      const letters = group.length > 1 ? yearLetters(index) : '';
      // 2025a, but n.d.-a: a hyphen keeps the letter from running into the abbreviation's stop.
      const joined = year ? `${when}${letters}` : `${when}-${letters}`;
      labels.set(reference.key, letters ? joined : when);
    });
  }
  return labels;
}

/** The authors of one citation in the text. */
function citedAuthors(reference: Reference, style: CitationStyle): string {
  const people = creatorsOf(reference);
  const korean = people[0] !== undefined && isHangulName(people[0]);
  const name = (person: Person) => (korean ? fullName(person) : familyOf(person));
  const lead = people[0];
  if (!lead) return `"${reference.title}"`;
  if (people.length >= 3) return `${name(lead)}${korean ? ' 외' : ' et al.'}`;
  const [first, second] = people.map(name);
  if (!second) return first ?? '';
  if (korean) return style === 'kci' ? `${first}·${second}` : `${first}, ${second}`;
  return style === 'kci' ? `${first} and ${second}` : `${first} & ${second}`;
}

/** The citation in the text of `references`, in the order given. */
export function inlineCitation(
  references: readonly Reference[],
  style: CitationStyle,
  labels: Map<string, string>,
): string {
  if (references.length === 0) return '';
  const year = (reference: Reference) => labels.get(reference.key) || reference.year || UNDATED;
  if (style === 'apa') {
    return `(${references.map((each) => `${citedAuthors(each, style)}, ${year(each)}`).join('; ')})`;
  }
  return references.map((each) => `${citedAuthors(each, style)}(${year(each)})`).join(', ');
}

/** The reference list of `references` in `style`, sorted, one entry each. */
export function bibliography(references: readonly Reference[], style: CitationStyle): Segment[][] {
  const labels = yearLabels(references);
  return sortReferences(references).map((reference) =>
    referenceSegments(reference, style, labels.get(reference.key) ?? reference.year),
  );
}

/** Segments as plain text. */
export const plainText = (segments: readonly Segment[]): string =>
  segments.map((each) => each.text).join('');

/** Whether `href` is an address a body may link to and a reader may follow out: http or https. */
const isWebAddress = (href: string): boolean =>
  /^https?:\/\/[^\s]/i.test(href) && isAllowedHref(href);

/** Segments as a paragraph of a body: italics as italic, an address as a link to itself. */
export function segmentsParagraph(segments: readonly Segment[]): DocNode {
  const content = segments
    .filter((each) => each.text !== '')
    .map((each): DocNode => {
      const marks: DocMark[] = [];
      if (each.italic && each.text.trim()) marks.push({ type: 'italic' });
      if (each.href && isWebAddress(each.href)) {
        marks.push({ type: 'link', attrs: { href: each.href } });
      }
      return marks.length > 0
        ? { type: 'text', text: each.text, marks }
        : { type: 'text', text: each.text };
    });
  return content.length > 0 ? { type: 'paragraph', content } : { type: 'paragraph' };
}

/** A reference list as the blocks of a body: a heading, then one paragraph per entry. */
export function bibliographyBlocks(heading: string, entries: readonly Segment[][]): DocNode[] {
  return [
    { type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: heading }] },
    ...entries.map(segmentsParagraph),
  ];
}
