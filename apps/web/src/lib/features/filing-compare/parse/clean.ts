/**
 * Text as the studio keeps it, whatever it came from: lines ended by `\n`
 * alone, no control character but the tab and the line's end, no lone half
 * of a surrogate pair, no character of zero width, spaces of every width
 * made plain spaces, nothing at the end of a line, and never more than one
 * empty line in a row. Every text a period holds passes here once, when it
 * is read or compared: what is shown and exported after holds nothing XML
 * or a body could not take.
 */

/** A class of characters from ranges of code points, written as escapes. */
function charClass(ranges: readonly (readonly [number, number])[]): string {
  const hex = (code: number): string => `\\u${code.toString(16).padStart(4, '0')}`;
  return `[${ranges.map(([from, to]) => (from === to ? hex(from) : `${hex(from)}-${hex(to)}`)).join('')}]`;
}

/** Control characters (but the tab and the line feed), DEL, and the C1 controls. */
const CONTROL = new RegExp(
  charClass([
    [0x0, 0x8],
    [0xb, 0xc],
    [0xe, 0x1f],
    [0x7f, 0x9f],
  ]),
  'g',
);
/** Half of a surrogate pair without its other half. */
const LONE_SURROGATE = new RegExp(
  `${charClass([[0xd800, 0xdbff]])}(?!${charClass([[0xdc00, 0xdfff]])})|(?<!${charClass([[0xd800, 0xdbff]])})${charClass([[0xdc00, 0xdfff]])}`,
  'g',
);
/** Characters of no width: joiners, marks of direction and of lines, the byte order mark. */
const ZERO_WIDTH = new RegExp(
  charClass([
    [0x200b, 0x200f],
    [0x2028, 0x202e],
    [0x2060, 0x2064],
    [0xfeff, 0xfeff],
  ]),
  'g',
);
/** Spaces of other widths: no-break, en, em, thin, ideographic. */
const WIDE_SPACE = new RegExp(
  charClass([
    [0xa0, 0xa0],
    [0x1680, 0x1680],
    [0x2000, 0x200a],
    [0x202f, 0x202f],
    [0x205f, 0x205f],
    [0x3000, 0x3000],
  ]),
  'g',
);

/** `text` without what no text of a filing should hold: no control character, nothing of no width. */
export function plainText(text: string): string {
  return text
    .replace(/\r\n?/g, '\n')
    .replace(CONTROL, '')
    .replace(LONE_SURROGATE, '')
    .replace(ZERO_WIDTH, '')
    .replace(WIDE_SPACE, ' ');
}

/**
 * `plainText`, its lines without spaces at their ends, never two empty lines in a row. A run
 * of spaces is matched only from its start (the lookbehind): tried from every space of a
 * long run that ends no line, the match would take the square of the run's length.
 */
export function cleanText(text: string): string {
  return plainText(text)
    .replace(/(?<![ \t])[ \t]+$/gm, '')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

/** `text` on one line, its runs of white space one space each. */
export const squash = (text: string): string => text.replace(/\s+/g, ' ').trim();

/**
 * `text` squashed cell by cell, its tabs kept: a row whose cells moved (`Revenue\t\t100`) is
 * not the row it was (`Revenue\t100`), while one whose spaces alone changed is. A line's end
 * is a space, as in `squash`.
 */
export const squashCells = (text: string): string => text.split('\t').map(squash).join('\t');
