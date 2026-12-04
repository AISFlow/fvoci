/**
 * The text of HTML or XML (a page saved from DART or EDGAR, a filing's XML,
 * the parts of a `.docx` or a `.hwpx`), read in one pass without a DOM and
 * without a regular expression over the markup: nothing is drawn, nothing
 * runs, nothing is fetched. A block (a paragraph, a heading) starts and ends
 * a line, so that two blocks have an empty line between them, as two
 * paragraphs of text have; a line break ends a line. A cell ends with a
 * tab, and a row its line, so a table reads as lines of cells, one under
 * the other, however the markup is laid out (its head and body, the white
 * space between its rows, are no lines). A cell spanning columns ends with
 * a tab for each, and one spanning rows leaves its columns empty in the
 * rows below (tables.ts), so that each cell stays under its header. What a
 * script, a style or a comment holds is dropped, as is a tag left open at
 * the end. Text is taken as written, its character references read
 * (entities.ts), its runs of white space one space.
 */
import { decodeEntities } from './entities.ts';
import { spanOf, Tables, type Collector } from './tables.ts';

/** Elements that end a line, by their local names in lower case. */
const BLOCKS = new Set([
  'address',
  'article',
  'aside',
  'blockquote',
  'body',
  'br',
  'caption',
  'dd',
  'div',
  'dl',
  'dt',
  'figcaption',
  'figure',
  'footer',
  'form',
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'header',
  'hr',
  'li',
  'linebreak',
  'main',
  'nav',
  'ol',
  'p',
  'pgbrk',
  'pre',
  'section',
  'table',
  'tbl',
  'title',
  'ul',
]);

/** Elements that end a row's line: a row, and the head, body and foot that hold rows. */
const ROWS = new Set(['tr', 'thead', 'tbody', 'tfoot']);
/** Elements that open or close a table. */
const TABLES = new Set(['table', 'tbl']);
/** Elements that give the cell they are in its span: Word's `gridSpan`, Hangul's `cellSpan`. */
const SPANS = new Set(['gridspan', 'cellspan']);

/** Elements that are a cell of a row: DART writes `TE` and `TU` beside `TD` and `TH`. */
const CELLS = new Set(['td', 'th', 'te', 'tu', 'tc']);
/** Elements that stand for a tab. */
const TABS = new Set(['tab']);
/** Elements whose content is not text of the filing. */
const SKIPPED = new Set([
  'script',
  'style',
  'noscript',
  'template',
  'head',
  'instrtext',
  'deltext',
  'parameters',
]);

/** Characters a tag's name is made of. */
const NAME_CHAR = /[\w:.-]/;

/** The local name of a tag, in lower case: `w:p` is `p`, `SECTION-1` is `section-1`. */
function localName(name: string): string {
  const colon = name.lastIndexOf(':');
  return (colon === -1 ? name : name.slice(colon + 1)).toLowerCase();
}

/** The white space HTML allows between an attribute's `=` and its value. */
const isSpace = (char: string | undefined): boolean =>
  char === ' ' || char === '\t' || char === '\n' || char === '\r' || char === '\f';

/**
 * Where the tag that opens at `from` (just after its `<`) ends: its `>`, a quoted value
 * skipped; -1 when it does not. A quote opens a value only where a value starts, after its
 * `=`: in a value written without quotes (`title=Company's`, `title=a='b`), which runs to
 * white space or the `>`, a quote or an `=` is a letter like any other.
 */
function tagEnd(markup: string, from: number): number {
  let quote = '';
  /** Among the names of attributes, just after an `=`, or in a value without quotes. */
  let place: 'names' | 'value' | 'unquoted' = 'names';
  for (let at = from; at < markup.length; at += 1) {
    const char = markup[at];
    if (quote) {
      if (char === quote) quote = '';
    } else if (char === '>') {
      return at;
    } else if (place === 'unquoted') {
      if (isSpace(char)) place = 'names';
    } else if (place === 'value') {
      if (char === '"' || char === "'") {
        quote = char;
        place = 'names';
      } else if (!isSpace(char)) {
        place = 'unquoted';
      }
    } else if (char === '=') {
      place = 'value';
    }
  }
  return -1;
}

/** Where the element `name` that opened before `from` closes: past its closing tag; the end when it does not. */
function closingEnd(markup: string, from: number, name: string): number {
  let at = from;
  for (;;) {
    const open = markup.indexOf('</', at);
    if (open === -1) return markup.length;
    let nameEnd = open + 2;
    while (nameEnd < markup.length && NAME_CHAR.test(markup[nameEnd] ?? '')) nameEnd += 1;
    if (localName(markup.slice(open + 2, nameEnd)) === name) {
      const end = markup.indexOf('>', nameEnd);
      return end === -1 ? markup.length : end + 1;
    }
    at = open + 2;
  }
}

/** Collects the text: white space run together, blocks ending lines, cells ending with tabs. */
class Collected implements Collector {
  readonly #parts: string[] = [];

  text(raw: string): void {
    const text = raw.replace(/\s+/g, ' ');
    if (text !== '') this.#parts.push(text);
  }

  verbatim(text: string): void {
    if (text !== '') this.#parts.push(text);
  }

  mark(separator: '\n' | '\t'): void {
    this.#parts.push(separator);
  }

  /** Ends `count` cells. */
  tabs(count: number): void {
    if (count > 0) this.#parts.push('\t'.repeat(count));
  }

  /**
   * Ends a row's line: once, where the row before ended its own. The white space laid out
   * between the rows of a table is no line of its own.
   */
  row(): void {
    while (this.#parts.at(-1) === ' ') this.#parts.pop();
    if (this.#parts.at(-1) !== '\n') this.#parts.push('\n');
  }

  joined(): string {
    return (
      this.#parts
        .join('')
        .replace(/ {2,}/g, ' ')
        // The one space left beside a tab or a line's end, never each tab rewritten: a table of
        // many spans is millions of them.
        .replace(/ (?=[\t\n])/g, '')
        .replace(/(?<=[\t\n]) /g, '')
        // From the start of a run of tabs alone: tried from each tab, a long run would take its square.
        .replace(/(?<!\t)\t+\n/g, '\n')
        .replace(/\n{3,}/g, '\n\n')
        .trim()
    );
  }
}

/** Where a declaration, a comment or a CDATA section that starts at `at` ends, its text kept in `into`. */
function skipSpecial(markup: string, at: number, into: Collected): number {
  if (markup.startsWith('<!--', at)) {
    const end = markup.indexOf('-->', at + 4);
    return end === -1 ? markup.length : end + 3;
  }
  if (markup.startsWith('<![CDATA[', at)) {
    const end = markup.indexOf(']]>', at + 9);
    into.verbatim(markup.slice(at + 9, end === -1 ? markup.length : end));
    return end === -1 ? markup.length : end + 3;
  }
  const end = markup.indexOf('>', at + 2);
  return end === -1 ? markup.length : end + 1;
}

/** What a tag does to the text: ends a line, a row or a cell, opens or closes a table, gives a cell its span, stands for a tab, or nothing. */
function effectOf(name: string): 'block' | 'row' | 'cell' | 'table' | 'span' | 'tab' | undefined {
  if (CELLS.has(name)) return 'cell';
  if (ROWS.has(name)) return 'row';
  if (TABLES.has(name)) return 'table';
  if (SPANS.has(name)) return 'span';
  if (TABS.has(name)) return 'tab';
  if (BLOCKS.has(name) || name.startsWith('section') || name.endsWith('title')) return 'block';
  return undefined;
}

/** A tag read at `open`: its local name, whether it closes or is empty, where its attributes start, and where it ends. */
interface Tag {
  name: string;
  closing: boolean;
  empty: boolean;
  attributes: number;
  end: number;
}

/** The tag that opens at `open`; undefined for a `<` that opens none, -1 as its end when it never ends. */
function readTag(markup: string, open: number): Tag | undefined {
  const closing = markup[open + 1] === '/';
  const nameStart = open + (closing ? 2 : 1);
  if (!/[a-z_]/i.test(markup[nameStart] ?? '')) return undefined;
  const end = tagEnd(markup, nameStart);
  let nameEnd = nameStart;
  while (nameEnd < markup.length && NAME_CHAR.test(markup[nameEnd] ?? '')) nameEnd += 1;
  const name = localName(markup.slice(nameStart, nameEnd));
  return { name, closing, empty: end > 0 && markup[end - 1] === '/', attributes: nameEnd, end };
}

/** The text of `markup`, by lines: blocks on lines of their own, cells parted by tabs. */
export function markupText(markup: string): string {
  const into = new Collected();
  const tables = new Tables(into);
  let at = 0;
  while (at < markup.length) {
    const open = markup.indexOf('<', at);
    into.text(decodeEntities(markup.slice(at, open === -1 ? markup.length : open)));
    if (open === -1) break;
    const next = markup[open + 1] ?? '';
    if (next === '!' || next === '?') {
      at = skipSpecial(markup, open, into);
      continue;
    }
    const tag = readTag(markup, open);
    if (!tag) {
      // A `<` that opens no tag (`a < b`) is text.
      into.text('<');
      at = open + 1;
      continue;
    }
    if (tag.end === -1) break;
    at = tag.end + 1;
    if (!tag.closing && !tag.empty && SKIPPED.has(tag.name)) {
      at = closingEnd(markup, at, tag.name);
      continue;
    }
    const effect = effectOf(tag.name);
    if (effect === 'cell') {
      const span = tag.closing
        ? undefined
        : spanOf(markup.slice(tag.attributes, tag.end), tag.name);
      tables.cell(span, tag.empty);
    } else if (effect === 'span') {
      if (!tag.closing) tables.span(spanOf(markup.slice(tag.attributes, tag.end), tag.name));
    } else if (effect === 'row') {
      if (tag.name === 'tr') tables.row(!tag.closing);
      else tables.group();
    } else if (effect === 'table') {
      if (!tag.empty) tables.table(tag.closing);
    } else if (effect === 'tab') {
      // A tab in a cell (a label set in) is a space of it: a tab parts cells.
      if (tables.inCell) into.text(' ');
      else into.mark('\t');
    } else if (effect === 'block') {
      // A paragraph in a cell does not end the row's line.
      if (tables.inCell) into.text(' ');
      else into.mark('\n');
    }
  }
  return into.joined();
}
