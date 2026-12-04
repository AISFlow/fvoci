/**
 * A decision letter read into items, deterministically: the same text gives
 * the same items. A referee's heading (lines.ts) starts that referee's
 * part, and a section's heading ("Major comments") a block of it of that
 * severity. In a block, a numbered comment starts an item and what follows
 * it goes on with it; bullets start items in a block that numbers nothing.
 * A referee who numbers nothing has an item of each paragraph. What comes
 * before the first heading (the editor's greeting), what comes before a
 * block's first comment (a summary of the paper), and a referee's unnamed
 * paragraphs where they number their comments elsewhere are passed over,
 * and counted.
 *
 * An item's severity is its section's; outside one, what its words say of
 * it (a typo is editorial), and major otherwise. Its code is given in the
 * letter's order (model.ts `numbered`).
 */
import type { RnrSeverity, RnrSource } from '$lib/logic/rnr-schema.ts';

import { itemKey, numbered, titleOf, type RnrItem } from '../model.ts';

import { cleanLetter, readLine, type Line } from './lines.ts';

/** The longest letter read, in characters; the rest is not read. */
export const MAX_LETTER_CHARS = 1_000_000;
/** The most items a letter gives. */
export const MAX_ITEMS = 500;

export interface ReadLetter {
  items: RnrItem[];
  /** Paragraphs passed over: greetings, summaries, a referee's unnumbered intro. */
  passedOver: number;
  /** The letter was longer than `MAX_LETTER_CHARS`, or gave more than `MAX_ITEMS` items. */
  cut: boolean;
}

interface Block {
  source: RnrSource | undefined;
  severity: RnrSeverity | undefined;
  lines: Line[];
}

/**
 * The letter's lines in blocks: one per referee's heading and per section's
 * heading under it. What follows a heading's colon is read as a line of its
 * own, once ("Reviewer 1: Minor comments", "Major comments: 1. ..."); what
 * follows a colon in that is text.
 */
function blocksOf(lines: readonly Line[]): Block[] {
  const blocks: Block[] = [{ source: undefined, severity: undefined, lines: [] }];
  const place = (line: Line, inside: boolean): void => {
    const current = blocks.at(-1);
    if (!current) return;
    if (line.kind === 'source' || line.kind === 'section') {
      const source = line.kind === 'source' ? line.source : current.source;
      const severity = line.kind === 'section' ? line.severity : undefined;
      blocks.push({ source, severity, lines: [] });
      if (line.rest) place(inside ? { kind: 'text', text: line.rest } : readLine(line.rest), true);
    } else if (line.kind !== 'label') current.lines.push(line);
  };
  for (const line of lines) place(line, false);
  return blocks.filter((block) => block.lines.some((line) => line.kind !== 'blank'));
}

/** What starts an item in a block: numbers where it has any, else bullets, else nothing. */
function startsOf(block: Block): 'numbered' | 'bullet' | undefined {
  if (block.lines.some((line) => line.kind === 'numbered')) return 'numbered';
  if (block.lines.some((line) => line.kind === 'bullet')) return 'bullet';
  return undefined;
}

/** A piece of an item: a line of text, a bullet inside it, or a paragraph's end. */
const textOf = (line: Line): string | undefined =>
  line.kind === 'text'
    ? line.text
    : line.kind === 'numbered' || line.kind === 'bullet'
      ? `- ${line.rest}`
      : undefined;

/** Lines joined as a comment: a line's wrap a space, a blank line a paragraph's end. */
function joined(pieces: readonly (string | undefined)[]): string {
  const paragraphs: string[][] = [[]];
  for (const piece of pieces) {
    const last = paragraphs.at(-1) ?? [];
    if (piece === undefined) {
      if (last.length > 0) paragraphs.push([]);
    } else if (piece.startsWith('- ') && last.length > 0) {
      paragraphs.push([piece]);
    } else {
      last.push(piece);
    }
  }
  return paragraphs
    .map((lines) => lines.join(' ').replace(/\s+/g, ' ').trim())
    .filter((text) => text !== '')
    .join('\n\n');
}

/** The comments of a block that numbers (or bullets) them; how many paragraphs before the first. */
function markedComments(block: Block, start: 'numbered' | 'bullet'): [string[], number] {
  const comments: (string | undefined)[][] = [];
  let intro = 0;
  let inIntro = false;
  for (const line of block.lines) {
    if (line.kind === start) {
      comments.push([line.rest]);
      continue;
    }
    const current = comments.at(-1);
    if (current) current.push(line.kind === 'blank' ? undefined : textOf(line));
    else if (line.kind === 'blank') inIntro = false;
    else if (!inIntro) [intro, inIntro] = [intro + 1, true];
  }
  return [
    comments.map((pieces) => withoutSignOff(joined(pieces))).filter((text) => text !== ''),
    intro,
  ];
}

/** The words that close a letter: "Best regards", "Sincerely", "Thank you", 감사합니다 (`\b` sees no word in Hangul). */
const CLOSING =
  /^(?:(?:sincerely(?:\s+yours)?|best(?:\s+(?:regards|wishes))?|kind(?:est)?\s+regards|regards|yours(?:\s+(?:sincerely|truly))?|thank\s+you(?:\s+(?:very|so)\s+much)?)\b|감사합니다|이상입니다)/iu;
/**
 * What may follow the closing words on their line: a mark, then nothing or
 * a name of up to four words ("Dr. Kim", 홍길동 드림); the lines under it
 * are the signature. A sentence after them is no closing.
 */
const AFTER_CLOSING = /^[,.!;:\-–—]?(?:\s+(?:\p{Lu}[\p{L}\p{N}.'’-]*|\p{Lo}+)){0,4}[ \t]*(?:\n|$)/u;
/** A thanks with more said: "Thank you for your consideration." It is no comment, but no closing either. */
const THANKS = /^(?:thank\s+you\b|(?:감사합니다|이상입니다)(?=$|[\s.,!]))/iu;

/**
 * Whether a paragraph closes the letter: its closing words with nothing but
 * a name after them. "Best linear unbiased estimates ..." is a comment.
 */
function isClosing(paragraph: string): boolean {
  const closing = paragraph.length <= 80 ? CLOSING.exec(paragraph) : null;
  return closing !== null && AFTER_CLOSING.test(paragraph.slice(closing[0].length));
}

/** A thanks said alone, on one line in one sentence: "Thank you for your consideration." */
const isThanks = (paragraph: string): boolean =>
  paragraph.length <= 80 && THANKS.test(paragraph) && !/\n|[.!?]\s+\S/u.test(paragraph);

/**
 * A comment without the closing that may end the letter after it, and what
 * follows that; thanks just before it (or at the comment's end) go with it.
 * A thanks with a comment after it stays: the comment is no sign-off.
 */
function withoutSignOff(comment: string): string {
  const paragraphs = comment.split('\n\n');
  const closing = paragraphs.findIndex((paragraph, at) => at > 0 && isClosing(paragraph));
  let end = closing < 0 ? paragraphs.length : closing;
  while (end > 1 && isThanks(paragraphs[end - 1] ?? '')) end -= 1;
  return paragraphs.slice(0, end).join('\n\n');
}

/**
 * A paragraph of each item, where the block numbers nothing: a closing
 * aside, and a thanks with nothing after it but thanks and closings, as in
 * `withoutSignOff`.
 */
function paragraphComments(block: Block): [string[], number] {
  const text = joined(
    block.lines.map((line) => (line.kind === 'blank' ? undefined : textOf(line))),
  );
  const paragraphs = text === '' ? [] : text.split('\n\n');
  const aside = paragraphs.map(isClosing);
  for (let at = paragraphs.length - 1; at >= 0; at -= 1) {
    if (!aside[at] && (aside[at + 1] ?? true) && isThanks(paragraphs[at] ?? '')) aside[at] = true;
  }
  const comments = paragraphs.filter((_, at) => !aside[at]);
  return [comments, paragraphs.length - comments.length];
}

const EDITORIAL_WORDS =
  /\b(?:typos?|typographical|grammar|grammatical|spelling|proofread(?:ing)?|punctuation|wording|copy-?edit(?:ing)?)\b|오탈자|오타|맞춤법|띄어쓰기|문법|표기/iu;
const MINOR_WORDS = /\bminor\b|사소|경미/iu;

/** The severity of a comment outside a section: what its words say, major otherwise. */
export function severityOf(comment: string): RnrSeverity {
  if (EDITORIAL_WORDS.test(comment)) return 'editorial';
  if (MINOR_WORDS.test(comment)) return 'minor';
  return 'major';
}

/** A comment's severity in a section of `section`: the section's, but a typo among minor ones is editorial. */
export function severityIn(section: RnrSeverity | undefined, comment: string): RnrSeverity {
  if (section === undefined) return severityOf(comment);
  return section === 'minor' && EDITORIAL_WORDS.test(comment) ? 'editorial' : section;
}

/** The comments of one referee's blocks, and how many paragraphs were passed over. */
function commentsOf(blocks: readonly Block[]): [RnrItem[], number] {
  const marks = blocks.some((block) => startsOf(block) !== undefined);
  const items: RnrItem[] = [];
  let passedOver = 0;
  for (const block of blocks) {
    const source = block.source;
    const start = startsOf(block);
    const intro = marks && block.severity === undefined && start === undefined;
    const paragraphs = joined(
      block.lines.map((line) => (line.kind === 'blank' ? undefined : textOf(line))),
    );
    if (source === undefined || intro) {
      passedOver += paragraphs === '' ? 0 : paragraphs.split('\n\n').length;
      continue;
    }
    const [comments, skipped] = start ? markedComments(block, start) : paragraphComments(block);
    passedOver += skipped;
    for (const comment of comments) {
      items.push({
        key: itemKey(),
        source,
        severity: severityIn(block.severity, comment),
        title: titleOf(comment),
        comment,
        code: '',
      });
    }
  }
  return [items, passedOver];
}

/** The items of a decision letter (`text`), numbered in the letter's order. */
export function readDecisionLetter(text: string): ReadLetter {
  const long = text.length > MAX_LETTER_CHARS;
  const lines = cleanLetter(long ? text.slice(0, MAX_LETTER_CHARS) : text)
    .split('\n')
    .map(readLine);
  const blocks = blocksOf(lines);
  const sources = [...new Set(blocks.map((block) => block.source))];
  const items: RnrItem[] = [];
  let passedOver = 0;
  let cut = long;
  for (const source of sources) {
    const [found, skipped] = commentsOf(blocks.filter((block) => block.source === source));
    passedOver += skipped;
    // Taken one at a time to the limit: a letter of many thousand points is no argument list.
    for (const item of found) {
      if (items.length < MAX_ITEMS) items.push(item);
      else cut = true;
    }
  }
  return { items: numbered(items), passedOver, cut };
}
