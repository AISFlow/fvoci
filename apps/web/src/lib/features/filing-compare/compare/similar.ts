/**
 * How alike two titles or two texts are, by what both have of the same:
 * titles by their pairs of letters (Dice's coefficient), which a Korean
 * title shares however its particles change (`우발부채 및 약정사항`,
 * `우발부채와 약정사항`); texts by their words. Every measure is from 0 (no
 * part shared) to 1 (the same parts).
 */

/** Words of a title that tell nothing of what it is about. */
const STOP_WORDS = new Set([
  'and',
  'of',
  'the',
  'for',
  'to',
  'in',
  'on',
  'our',
  '및',
  '등',
  '관련',
]);

/** A title as titles are compared: its words in lower case, without marks, particles of joining, or words of no weight. */
export function normalLabel(label: string): string {
  return label
    .normalize('NFKC')
    .toLowerCase()
    .replaceAll('&', ' and ')
    .replace(/\((?:kam|cam|계속|continued)\)/g, ' ')
    .replace(/[^\p{L}\p{N}]+/gu, ' ')
    .split(' ')
    .filter((word) => word !== '' && !STOP_WORDS.has(word))
    .join(' ');
}

/** The pairs of letters of a text, spaces left out; a text of one letter is its own. */
export function letterPairs(text: string): Set<string> {
  const letters = text.replace(/\s+/g, '');
  const pairs = new Set<string>();
  if (letters.length === 1) pairs.add(letters);
  for (let at = 0; at + 1 < letters.length; at += 1) pairs.add(letters.slice(at, at + 2));
  return pairs;
}

/** The words of a text, in lower case: at most `most` of them, the first. */
export function wordSet(text: string, most: number): Set<string> {
  const words = new Set<string>();
  for (const found of text.toLowerCase().matchAll(/[\p{L}\p{N}]+/gu)) {
    words.add(found[0]);
    if (words.size >= most) break;
  }
  return words;
}

/** Dice's coefficient: twice what both share, over what each has. */
export function dice(a: ReadonlySet<string>, b: ReadonlySet<string>): number {
  if (a.size === 0 || b.size === 0) return 0;
  const [small, large] = a.size <= b.size ? [a, b] : [b, a];
  let shared = 0;
  for (const part of small) if (large.has(part)) shared += 1;
  return (2 * shared) / (a.size + b.size);
}
