/**
 * The HTML tags written in Markdown, read as CommonMark reads an open tag and
 * a closing one: a name of ASCII letters, digits and `-` that starts with a
 * letter, in any case; for an open tag, then its attributes, each a name and
 * perhaps `=` and a value, bare or quoted, and `>` or `/>`. A character that
 * cannot go on with a tag ends the reading of it there: that `<` starts no
 * tag. Toggles are written so (`<details>`, `<summary>`); the Markdown around
 * them is left to what reads it.
 */

/** A tag: its name in lower case, whether it closes, and where it ends (past its `>` or `/>`). */
export interface HtmlTag {
  readonly name: string;
  readonly closing: boolean;
  readonly end: number;
}

const isLetter = (char = ''): boolean =>
  (char >= 'a' && char <= 'z') || (char >= 'A' && char <= 'Z');
const isDigit = (char = ''): boolean => char >= '0' && char <= '9';
const isNameChar = (char = ''): boolean => isLetter(char) || isDigit(char) || char === '-';
const isSpace = (char = ''): boolean => char !== '' && char.trim() === '';
const startsAttribute = (char = ''): boolean => isLetter(char) || char === '_' || char === ':';
const isAttributeChar = (char = ''): boolean =>
  startsAttribute(char) || isDigit(char) || char === '.' || char === '-';
/** A character of a bare value: none of white space, quotes, `=`, `<`, `>` and the backtick. */
const isBareValueChar = (char = ''): boolean =>
  char !== '' && !isSpace(char) && !'"\'=<>`'.includes(char);

const skipSpace = (text: string, at: number): number => {
  let end = at;
  while (isSpace(text[end])) end += 1;
  return end;
};

/**
 * Where an open tag whose attributes start at `at` (just past its name) ends:
 * past its `>` or `/>`; undefined at a character that cannot go on with it.
 * Each step moves on, and a quoted value is found with one search, so reading
 * a tag costs what it reads.
 */
function openTagEnd(text: string, at: number): number | undefined {
  let end = at;
  for (;;) {
    const spaced = isSpace(text[end]);
    end = skipSpace(text, end);
    if (text[end] === '>') return end + 1;
    if (text.startsWith('/>', end)) return end + 2;
    // An attribute stands after white space, and starts as a name does.
    if (!spaced || !startsAttribute(text[end])) return undefined;
    end += 1;
    while (isAttributeChar(text[end])) end += 1;
    const equals = skipSpace(text, end);
    if (text[equals] !== '=') continue;
    end = skipSpace(text, equals + 1);
    const quote = text.charAt(end);
    if (quote === '"' || quote === "'") {
      const closing = text.indexOf(quote, end + 1);
      if (closing < 0) return undefined;
      end = closing + 1;
    } else {
      if (!isBareValueChar(quote)) return undefined;
      while (isBareValueChar(text[end])) end += 1;
    }
  }
}

/** The tag `text` has at `at` (its `<`); undefined for none. */
export function tagAt(text: string, at: number): HtmlTag | undefined {
  if (text[at] !== '<') return undefined;
  const closing = text[at + 1] === '/';
  const start = at + (closing ? 2 : 1);
  if (!isLetter(text[start])) return undefined;
  let end = start + 1;
  while (isNameChar(text[end])) end += 1;
  const name = text.slice(start, end).toLowerCase();
  if (!closing) {
    const past = openTagEnd(text, end);
    return past === undefined ? undefined : { name, closing, end: past };
  }
  end = skipSpace(text, end);
  return text[end] === '>' ? { name, closing, end: end + 1 } : undefined;
}

/** The tag `name` (an open one, or a closing one) at `at`; undefined for any other. */
export function tagNamedAt(
  text: string,
  at: number,
  name: string,
  closing = false,
): HtmlTag | undefined {
  const tag = tagAt(text, at);
  return tag?.name === name && tag.closing === closing ? tag : undefined;
}

/**
 * The tags of `text`, each with where its `<` is. The next is looked for past
 * a tag, never in its quoted values, and past a `<` that starts none. That
 * keeps the whole reading linear: a reading that goes on past a later `<`
 * holds it in a quoted value, where the one from that `<` is outside quotes;
 * a quote only swaps two of the three places (outside, in `"`, in `'`), so
 * readings that overlap are never in the same one, and at most three go on
 * at any character.
 */
export function* tagsIn(text: string): Generator<HtmlTag & { start: number }> {
  let start = text.indexOf('<');
  while (start >= 0) {
    const tag = tagAt(text, start);
    if (tag) yield { ...tag, start };
    start = text.indexOf('<', tag ? tag.end : start + 1);
  }
}

/** Whether a backslash of its own escapes the character at `at`: an odd number of them before it. */
export function isEscaped(text: string, at: number): boolean {
  let slashes = 0;
  for (let before = at - 1; before >= 0 && text[before] === '\\'; before -= 1) slashes += 1;
  return slashes % 2 === 1;
}

/** The first `</name>` of `text` from `from` that no backslash of its own escapes: where it starts and ends. */
export function closedAfter(
  text: string,
  from: number,
  name: string,
): { start: number; end: number } | undefined {
  for (let start = text.indexOf('<', from); start >= 0; start = text.indexOf('<', start + 1)) {
    const tag = isEscaped(text, start) ? undefined : tagNamedAt(text, start, name, true);
    if (tag) return { start, end: tag.end };
  }
  return undefined;
}

/** Where a line's own text starts: past at most three spaces, as a block of HTML may be indented. */
function indentOf(line: string): number {
  let at = 0;
  while (at < 3 && line[at] === ' ') at += 1;
  return at;
}

/** Whether a line of Markdown opens a toggle (`<details>`, at most three spaces in). */
export const opensDetailsLine = (line: string): boolean =>
  tagNamedAt(line, indentOf(line), 'details') !== undefined;

/** Whether a line of Markdown is a toggle's `</details>` and nothing after it, at most three spaces in. */
export const closesDetailsLine = (line: string): boolean =>
  tagNamedAt(line, indentOf(line), 'details', true)?.end === line.length;
