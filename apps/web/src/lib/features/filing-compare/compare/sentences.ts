/**
 * The sentences of a section, and which of them one year has and the other
 * has not: what was written anew, and what was taken out. Sentences end at
 * a line's end, and after a period, a question or an exclamation mark that
 * a space follows: a Korean sentence's `다.`, an English one's after a
 * small letter, a number or a closing mark, not an abbreviation of capitals
 * (`U.S.`). A line of a table's cells is read with its cells kept apart
 * (`Revenue | | 100 | 90`), so that a row whose cells moved is one taken
 * out and one written. They are counted as many as they occur: a sentence
 * written twice and kept once is one taken out. Found in one pass over each
 * side.
 */
import { squash } from '../parse/clean.ts';

/** The most sentences of each side that a pair keeps to show (compare.ts). */
export const MAX_CHANGED_SENTENCES = 200;

/** A sentence's end: what ends it, then the space after it. */
const SENTENCE_END = /(?<=[다요음함됨임]\.|[\p{Ll}\p{N})%"'”’]\.|[!?。])\s+/u;

/** The sentences of `text`, each on one line. */
export function sentencesOf(text: string): string[] {
  return text
    .split('\n')
    .flatMap((line) => line.split(SENTENCE_END))
    .map((sentence) => squash(sentence.split('\t').join(' | ')))
    .filter(Boolean);
}

/** The sentences of one side that the other has not, and those of the other that it has not. */
export interface SentenceChanges {
  removed: string[];
  added: string[];
}

/** How many times each sentence occurs. */
function counted(sentences: readonly string[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const sentence of sentences) counts.set(sentence, (counts.get(sentence) ?? 0) + 1);
  return counts;
}

/** The sentences of `from` beyond those `other` has as many of, in order. */
function beyond(from: readonly string[], other: ReadonlyMap<string, number>): string[] {
  const left = new Map(other);
  const out: string[] = [];
  for (const sentence of from) {
    const kept = left.get(sentence) ?? 0;
    if (kept > 0) left.set(sentence, kept - 1);
    else out.push(sentence);
  }
  return out;
}

/**
 * The sentences taken out of `prior` and written anew in `current`, every one of them: what
 * is read for signals (risk.ts) before `keptToShow` holds them to what is shown.
 */
export function sentenceChanges(prior: string, current: string): SentenceChanges {
  const before = sentencesOf(prior);
  const after = sentencesOf(current);
  return { removed: beyond(before, counted(after)), added: beyond(after, counted(before)) };
}

/** `changes` held to the first `MAX_CHANGED_SENTENCES` of each side. */
export const keptToShow = (changes: SentenceChanges): SentenceChanges => ({
  removed: changes.removed.slice(0, MAX_CHANGED_SENTENCES),
  added: changes.added.slice(0, MAX_CHANGED_SENTENCES),
});
