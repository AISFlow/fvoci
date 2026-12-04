/**
 * A filing cut into sections at its headings (headings.ts): the notes, the
 * items, the key or critical audit matters and each matter in them, the
 * other headings of the report. What comes before the first heading is a
 * section of its own. A heading that repeats an item or a note further on
 * with next to nothing under it (a table of contents that wrote no page
 * numbers) gives its place to the later one.
 *
 * A filing with fewer than two such headings is cut where it has headings
 * of its own: short lines that end no sentence, after an empty line and
 * before text. One without those is cut into its paragraphs. A filing is
 * cut into at most `MAX_SECTIONS`; what follows goes into the last.
 */
import { squash } from './clean.ts';
import {
  bareTitle,
  headingOf,
  placeAfter,
  type Heading,
  type Place,
  type SectionKind,
} from './headings.ts';
import { MAX_SECTIONS } from './limits.ts';

export type { SectionKind } from './headings.ts';

/** A section of a filing. */
export interface Section {
  /** Where it is among the filing's sections. */
  index: number;
  kind: SectionKind;
  /** The note's or item's number as written (`14`, `1A`). */
  number: string | undefined;
  /** Its heading as written; empty for what comes before the first. */
  title: string;
  /** Its heading's words without the number: what sections are paired by. */
  label: string;
  /** What is under its heading, by lines. */
  body: string;
}

/** A filing cut into sections, and how. */
export interface Segmented {
  sections: Section[];
  /** How it was cut: at the headings of a filing, at headings of its own, or into paragraphs. */
  by: 'filing' | 'headings' | 'paragraphs';
  /** It had more than `MAX_SECTIONS`; the rest is in the last. */
  capped: boolean;
}

/** A heading found on a line. */
interface Cut {
  at: number;
  heading: Heading;
}

/** Under an item or a note, less than this is no section: a line of a table of contents. */
const NEXT_TO_NOTHING = 40;
/** The longest line that is a heading of a filing's own. */
const OWN_HEADING = 60;
/** How much of a paragraph names it, as a section. */
const PARAGRAPH_NAME = 48;

/** The headings of a filing among its lines. */
function filingCuts(lines: readonly string[]): Cut[] {
  let place: Place = { notes: false, audit: undefined };
  const cuts: Cut[] = [];
  lines.forEach((line, at) => {
    const heading = headingOf(line, place);
    if (!heading) return;
    cuts.push({ at, heading });
    place = placeAfter(place, heading);
  });
  return cuts;
}

/** Whether a line is a heading of the filing's own: short, ending no sentence, between an empty line and text. */
function ownHeading(lines: readonly string[], at: number): boolean {
  const text = (lines[at] ?? '').trim();
  if (text.length < 2 || text.length > OWN_HEADING || !/\p{L}/u.test(text)) return false;
  if (/[.,;:!?。]$|(?:니다|있다|없다|한다|된다|이다|였다|었다|했다)$/.test(text)) return false;
  if (text.split(/\s+/).length > 8) return false;
  const before = at === 0 || (lines[at - 1] ?? '').trim() === '';
  const after = (lines[at + 1] ?? '').trim() !== '';
  return before && after;
}

/** The headings a filing has of its own. */
function ownCuts(lines: readonly string[]): Cut[] {
  return lines.flatMap((line, at) =>
    ownHeading(lines, at)
      ? [
          {
            at,
            heading: { kind: 'heading' as const, number: undefined, label: bareTitle(line.trim()) },
          },
        ]
      : [],
  );
}

/** The sections between `cuts`, with what comes before the first. */
function sectionsAt(lines: readonly string[], cuts: readonly Cut[]): Section[] {
  const sections: Section[] = [];
  const preamble = lines
    .slice(0, cuts[0]?.at ?? lines.length)
    .join('\n')
    .trim();
  if (preamble) {
    sections.push({
      index: 0,
      kind: 'block',
      number: undefined,
      title: '',
      label: '',
      body: preamble,
    });
  }
  cuts.forEach((cut, which) => {
    const end = cuts[which + 1]?.at ?? lines.length;
    const bodyLines = lines.slice(cut.at + 1, end);
    let { label } = cut.heading;
    let title = squash((lines[cut.at] ?? '').replace(/^\s*#{1,6}\s+/, ''));
    // `Note 11` on a line of its own: its title is the next line, in its heading as in its label.
    const first = bodyLines.findIndex((line) => line.trim() !== '');
    const next = bodyLines[first]?.trim() ?? '';
    if (label === '' && first !== -1 && next.length <= OWN_HEADING && !/[.。]$/.test(next)) {
      label = bareTitle(next);
      title = `${title} — ${squash(next)}`;
      bodyLines.splice(0, first + 1);
    }
    sections.push({
      index: 0,
      kind: cut.heading.kind,
      number: cut.heading.number,
      title,
      label,
      body: bodyLines.join('\n').trim(),
    });
  });
  return sections;
}

/** What tells an item or a note apart from another: its kind and its number. */
const numberKey = (section: Section): string => `${section.kind}:${section.number ?? ''}`;

/**
 * The sections without the lines of a table of contents: an item or a note with next to
 * nothing under it, repeated later, joined to the section kept before it. Each number's last
 * place is found first, in one pass, and what a kept section is joined is gathered and
 * joined once: a filing of many such lines takes no longer than its length.
 */
function withoutContents(sections: readonly Section[]): Section[] {
  const lastAt = new Map<string, number>();
  sections.forEach((section, at) => {
    if (section.kind === 'item' || section.kind === 'note') lastAt.set(numberKey(section), at);
  });
  const kept: { section: Section; joined: string[] }[] = [];
  sections.forEach((section, at) => {
    const repeated =
      (section.kind === 'item' || section.kind === 'note') &&
      section.body.length < NEXT_TO_NOTHING &&
      (lastAt.get(numberKey(section)) ?? -1) > at;
    const last = kept.at(-1);
    if (repeated && last) last.joined.push(section.title, section.body);
    else if (!repeated) kept.push({ section, joined: [] });
  });
  return kept.map(({ section, joined }) =>
    joined.length === 0
      ? section
      : { ...section, body: [section.body, ...joined].filter(Boolean).join('\n') },
  );
}

/** A filing's paragraphs, as sections named by their first words. */
function paragraphs(text: string): Section[] {
  return text
    .split(/\n\s*\n/)
    .map((paragraph) => paragraph.trim())
    .filter(Boolean)
    .map((body) => {
      const words = squash(body);
      const label = words.length > PARAGRAPH_NAME ? `${words.slice(0, PARAGRAPH_NAME)}…` : words;
      return { index: 0, kind: 'block' as const, number: undefined, title: label, label, body };
    });
}

/** The sections, at most `MAX_SECTIONS`, numbered in order. */
function numberedSections(sections: Section[]): { sections: Section[]; capped: boolean } {
  const capped = sections.length > MAX_SECTIONS;
  const kept = sections.slice(0, MAX_SECTIONS);
  const last = kept.at(-1);
  if (capped && last) {
    const rest = sections.slice(MAX_SECTIONS).map((section) => [section.title, section.body]);
    last.body = [last.body, ...rest.flat()].filter(Boolean).join('\n');
  }
  kept.forEach((section, at) => {
    section.index = at;
  });
  return { sections: kept, capped };
}

/** `text` (clean.ts) cut into sections. */
export function segment(text: string): Segmented {
  const lines = text.split('\n');
  const cuts = filingCuts(lines);
  if (cuts.length >= 2) {
    return { ...numberedSections(withoutContents(sectionsAt(lines, cuts))), by: 'filing' };
  }
  const own = ownCuts(lines);
  if (own.length >= 2) return { ...numberedSections(sectionsAt(lines, own)), by: 'headings' };
  return { ...numberedSections(paragraphs(text)), by: 'paragraphs' };
}
