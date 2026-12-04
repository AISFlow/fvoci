/**
 * An item of a decision letter: one comment of one referee, as the studio
 * reads it from the letter (parse/decision-letter.ts), shows it to be
 * corrected, and adds it to the board as a card (materialize.ts).
 */
import {
  codeNumber,
  RNR_SOURCES,
  SOURCE_PREFIX,
  type RnrSeverity,
  type RnrSource,
} from '$lib/logic/rnr-schema.ts';

export interface RnrItem {
  /** Stable while the item is shown, for keyed lists. */
  key: string;
  source: RnrSource;
  severity: RnrSeverity;
  /** A short title: the first sentence of the comment, cut short. */
  title: string;
  /** The comment as the referee wrote it, its paragraphs apart by a blank line. */
  comment: string;
  /** Its code, given by `numbered`: `R1.2`. */
  code: string;
}

/** What the reader changes of an item before it is added. */
export type ItemPatch = Partial<Pick<RnrItem, 'source' | 'severity' | 'title'>>;

/** The longest title the studio makes of a comment. */
export const TITLE_LENGTH = 80;

/**
 * The first sentence of `comment`, at most `TITLE_LENGTH` characters, cut at
 * a word. Characters are counted and cut whole: an emoji's two halves are
 * never parted (half of one is no text a server takes).
 */
export function titleOf(comment: string): string {
  const line = comment.replace(/\s+/g, ' ').trim();
  const sentence = (/^(.+?[.?!。])(?:\s|$)/u.exec(line)?.[1] ?? line).replace(/[.。]$/u, '');
  const chars = Array.from(sentence);
  if (chars.length <= TITLE_LENGTH) return sentence;
  const cut = chars.slice(0, TITLE_LENGTH - 1).join('');
  const space = cut.lastIndexOf(' ');
  return `${(space > TITLE_LENGTH / 2 ? cut.slice(0, space) : cut).trimEnd()}…`;
}

/**
 * The items in the letter's order (the editor first, then the associate
 * editor and the reviewers, each source's items as they came), each given
 * its code: a source's items are numbered after the highest number the
 * board has given that source's codes already (`taken`), so items read
 * into a board a second time do not take codes it has.
 */
/**
 * The highest code number counted in numbering after a board's codes: one
 * above it is passed over (and not given again), so that the numbers after
 * the highest stay exact, far below 2^53.
 */
const HIGHEST_COUNTED = 999_999_999_999_999;

export function numbered(items: readonly RnrItem[], taken: readonly string[] = []): RnrItem[] {
  const ordered = RNR_SOURCES.flatMap((source) => items.filter((item) => item.source === source));
  const next = new Map<RnrSource, number>();
  const had = new Map<RnrSource, Set<number>>();
  for (const source of RNR_SOURCES) {
    const numbers = new Set<number>();
    for (const code of taken) {
      const number = codeNumber(code, SOURCE_PREFIX[source]);
      if (number !== undefined) numbers.add(number);
    }
    had.set(source, numbers);
    // Folded, not spread: a board of many cards is no argument list.
    let highest = 0;
    for (const number of numbers)
      if (number <= HIGHEST_COUNTED) highest = Math.max(highest, number);
    next.set(source, highest);
  }
  return ordered.map((item) => {
    const numbers = had.get(item.source);
    let number = (next.get(item.source) ?? 0) + 1;
    // A code above the highest counted may be among them: none is given twice.
    while (numbers?.has(number)) number += 1;
    next.set(item.source, number);
    return { ...item, code: `${SOURCE_PREFIX[item.source]}.${number}` };
  });
}

let made = 0;
/** A key no other item shown has. */
export function itemKey(): string {
  made += 1;
  return `item-${made}`;
}

/** The items with the one at `at` joined to the one before it, of the same source. */
export function mergeUp(items: readonly RnrItem[], at: number): RnrItem[] {
  const item = items[at];
  const before = items[at - 1];
  if (!item || before?.source !== item.source) return [...items];
  const joined: RnrItem = { ...before, comment: `${before.comment}\n\n${item.comment}` };
  return [...items.slice(0, at - 1), joined, ...items.slice(at + 1)];
}

/**
 * Where a comment is split in two: at its first paragraph break, or with
 * one paragraph at the end of the sentence nearest its middle; none for one
 * sentence.
 */
export function splitPoint(comment: string): number | undefined {
  const paragraph = comment.indexOf('\n\n');
  if (paragraph > 0) return paragraph;
  const ends = [...comment.matchAll(/[.?!。]\s+/gu)].map((end) => end.index + end[0].length);
  const inside = ends.filter((end) => end < comment.trimEnd().length);
  if (inside.length === 0) return undefined;
  const middle = comment.length / 2;
  return inside.reduce((best, end) =>
    Math.abs(end - middle) < Math.abs(best - middle) ? end : best,
  );
}

/** The items with the one at `at` split in two (`splitPoint`), both of its source and severity. */
export function splitAt(items: readonly RnrItem[], at: number): RnrItem[] {
  const item = items[at];
  const point = item ? splitPoint(item.comment) : undefined;
  if (!item || point === undefined) return [...items];
  const [head, tail] = [item.comment.slice(0, point).trim(), item.comment.slice(point).trim()];
  const second: RnrItem = { ...item, key: itemKey(), comment: tail, title: titleOf(tail) };
  return [...items.slice(0, at), { ...item, comment: head }, second, ...items.slice(at + 1)];
}
