/**
 * What the studio's panel says of a document: its headings, in order, and how
 * many characters, words and paragraphs it has.
 *
 * A Word or Hangul document's headings are its paragraphs set as headings
 * (studio-blocks.ts); a Markdown file's, its lines that start with `#`
 * (outside fenced code). A text file's paragraphs are its runs of lines
 * between blank ones.
 */
import type { Block } from './studio-blocks.ts';

export interface Heading {
  readonly level: number;
  readonly text: string;
  /** The paragraph's index, or for a text file the offset of the heading's line. */
  readonly at: number;
}

export interface Stats {
  /** Characters as a reader counts them (code points), spaces included. */
  readonly characters: number;
  readonly words: number;
  readonly paragraphs: number;
}

const HEADING = /^(#{1,6})[ \t]+(.+?)[ \t#]*$/;
/** A fence of code: three or more backticks or tildes, indented three spaces at most. */
const FENCE = /^ {0,3}(`{3,}|~{3,})(.*)$/;

/**
 * The headings of a Markdown text, by the offset of their lines. A fence of
 * code is closed as CommonMark closes it: by one of the same character, at
 * least as long, with nothing after it but spaces.
 */
export function markdownHeadings(text: string): Heading[] {
  const headings: Heading[] = [];
  let at = 0;
  let open = '';
  for (const line of text.split('\n')) {
    const fence = FENCE.exec(line);
    const run = fence?.[1] ?? '';
    const rest = fence?.[2] ?? '';
    const wasOpen = open !== '';
    if (!open && fence && !(run.startsWith('`') && rest.includes('`'))) open = run;
    else if (open && run.startsWith(open[0] ?? '') && run.length >= open.length && !rest.trim())
      open = '';
    const match = wasOpen || open ? null : HEADING.exec(line);
    if (match) headings.push({ level: match[1]?.length ?? 1, text: match[2] ?? '', at });
    at += line.length + 1;
  }
  return headings;
}

/** The headings of a document: of its text where it is a text file, else of its paragraphs. */
export function headingsOf(
  isText: boolean,
  blocks: readonly Block[],
  texts: readonly string[],
): Heading[] {
  if (isText) return markdownHeadings(texts[0] ?? '');
  return blocks.flatMap((block, index) =>
    block.level > 0 ? [{ level: block.level, text: texts[index] ?? block.text, at: index }] : [],
  );
}

/** How many characters a text has, as code points (a syllable is one), line breaks not counted. */
function characterCount(text: string): number {
  let count = 0;
  for (let index = 0; index < text.length; index += 1) {
    const code = text.charCodeAt(index);
    // A line break is no character; the second half of a surrogate pair was counted with the first.
    if (code === 10 || code === 13 || (code >= 0xdc00 && code <= 0xdfff)) continue;
    count += 1;
  }
  return count;
}

/** The figures of a document: of its text where it is a text file, else of its paragraphs' texts. */
export function statsOf(isText: boolean, texts: readonly string[]): Stats {
  const paragraphs = isText
    ? (texts[0] ?? '').split(/\n[ \t]*\n/).filter((part) => part.trim() !== '').length
    : texts.filter((text) => text.trim() !== '').length;
  const all = texts.join('\n');
  return {
    characters: characterCount(all),
    words: all.split(/\s+/).filter((word) => word !== '').length,
    paragraphs,
  };
}
