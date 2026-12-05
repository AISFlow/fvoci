/**
 * Quiz answers written as `<details>` inside the entries of a list: `1. Question`, then
 * the answer's `<details>` indented as the entry's own content (four spaces under
 * `1.`), after a blank line or none. CommonMark reads those spaces as the entry's,
 * not as indented code; and a toggle stands only in the document itself, not in a list
 * entry (`markdown.ts`). So the toggle and the rest of its entry come out of the list:
 * they lose the entry's indentation and stand after the question, which stays an entry
 * of its list (the next entry then starts a list of its own, numbered on from it).
 */
import { opensDetailsLine } from '$lib/logic/markdown-html.ts';

import {
  ATX_HEADING_OR_HR,
  isFenceCloser,
  lineHasActiveDetails,
  parseFenceOpener,
  type Fence,
} from './quiz-markdown-lines.ts';

/** The marker of a list entry (`1.`, `1)`, `-`, `+`, `*`) as its line starts, up to three spaces in. */
const LIST_MARKER = /^ {0,3}(?:\d{1,9}[.)]|[-+*])(?=[ \t]|$)/;

/** The columns of a line's leading spaces and tabs (a tab to the next multiple of 4). */
function indentOf(line: string): number {
  let col = 0;
  for (const ch of line) {
    if (ch === ' ') col += 1;
    else if (ch === '\t') col += 4 - (col % 4);
    else break;
  }
  return col;
}

/** `line` without its first `columns` columns of indentation; a tab split stays as spaces. */
function stripColumns(line: string, columns: number): string {
  let col = 0;
  let at = 0;
  while (at < line.length && col < columns) {
    const ch = line[at];
    if (ch === ' ') col += 1;
    else if (ch === '\t') col += 4 - (col % 4);
    else break;
    at += 1;
  }
  return ' '.repeat(Math.max(0, col - columns)) + line.slice(at);
}

/**
 * The column, from the start of `line`, where the content of the list entry it opens
 * starts (CommonMark §5.2: one to four spaces after the marker, one where there are more
 * or none). Undefined where it opens none.
 */
function entryContentColumn(line: string): number | undefined {
  if (ATX_HEADING_OR_HR.test(line)) return undefined;
  const marker = LIST_MARKER.exec(line);
  if (!marker) return undefined;
  const after = line.slice(marker[0].length);
  const spaces = indentOf(after);
  return marker[0].length + (after.trim() === '' || spaces > 4 ? 1 : spaces);
}

/** A block quote's start, up to three spaces in. */
const BLOCK_QUOTE = /^ {0,3}>/;

/** Whether a line starts a block that ends a paragraph, rather than continuing it lazily. */
function startsBlock(line: string): boolean {
  return (
    entryContentColumn(line) !== undefined ||
    parseFenceOpener(line) !== undefined ||
    ATX_HEADING_OR_HR.test(line) ||
    BLOCK_QUOTE.test(line) ||
    opensDetailsLine(line)
  );
}

/** Lines of quiz Markdown with the toggles of list entries taken out ({@link hoistListDetails}). */
export interface Hoisted {
  readonly lines: string[];
  /**
   * The indexes of the lines of a fence opened in a list entry, from the line it opens on
   * to the last: code, which a reading of whole lines (a fence opens at most three spaces
   * in) takes for text where the entry's content starts on its marker's line or four or
   * more columns in.
   */
  readonly code: ReadonlySet<number>;
}

/**
 * `lines` with every `<details>` that opens in a list entry's content (at most three
 * columns past it, outside code) taken out of its list, with the rest of that entry:
 * their lines lose as much indentation as the toggle's line has, up to the first line
 * indented less than the entry's content, before which a blank line ends what was taken
 * out (so that a next entry numbered 2 or more starts a list, not a paragraph's line).
 *
 * As CommonMark reads an entry: a fence may open on its marker's line, and an entry
 * with nothing on that line ends at the first blank line (§5.2).
 */
export function hoistListDetails(lines: readonly string[]): Hoisted {
  const out: string[] = [];
  const code = new Set<number>();
  /** The content columns of the open list entries, outermost first. */
  const entries: number[] = [];
  let fence: { fence: Fence; at: number } | undefined;
  let hoisted: { at: number; strip: number } | undefined;
  let inParagraph = false;
  /** Whether the innermost entry has had nothing yet but its marker. */
  let emptyEntry = false;
  for (const line of lines) {
    const blank = line.trim() === '';
    const indent = indentOf(line);
    if (hoisted !== undefined) {
      if (blank || indent >= hoisted.at) {
        out.push(stripColumns(line, hoisted.strip));
        continue;
      }
      hoisted = undefined;
      fence = undefined;
      inParagraph = false;
      if (out.at(-1)?.trim() !== '') out.push('');
    }
    out.push(line);
    if (blank) {
      inParagraph = false;
      if (fence !== undefined && fence.at > 0) code.add(out.length - 1);
      if (emptyEntry) entries.pop();
      emptyEntry = false;
      continue;
    }
    emptyEntry = false;
    const lazy = inParagraph && fence === undefined && !startsBlock(line.trimStart());
    while (!lazy && entries.length > 0 && indent < (entries.at(-1) ?? 0)) entries.pop();
    if (fence !== undefined && indent < fence.at) fence = undefined;
    const base = entries.at(-1) ?? 0;
    const own = indent >= base ? stripColumns(line, base) : line;
    if (fence !== undefined) {
      if (fence.at > 0) code.add(out.length - 1);
      if (isFenceCloser(own, fence.fence)) fence = undefined;
      continue;
    }
    const opener = parseFenceOpener(own);
    if (opener !== undefined) {
      fence = { fence: opener, at: base };
      if (base > 0) code.add(out.length - 1);
      inParagraph = false;
      continue;
    }
    const content = indentOf(own) < 4 ? entryContentColumn(own) : undefined;
    if (content !== undefined) {
      entries.push(base + content);
      const rest = own.slice(content);
      const opens = parseFenceOpener(rest);
      if (opens !== undefined) {
        fence = { fence: opens, at: base + content };
        code.add(out.length - 1);
      }
      inParagraph = opens === undefined && rest.trim() !== '';
      emptyEntry = rest.trim() === '';
      continue;
    }
    if (entries.length > 0 && !lazy && opensDetailsLine(own) && lineHasActiveDetails(own)) {
      out[out.length - 1] = line.trimStart();
      // Its lines keep what they have past the toggle's own indentation.
      hoisted = { at: base, strip: indent };
      entries.length = 0;
      inParagraph = false;
      continue;
    }
    inParagraph = !ATX_HEADING_OR_HR.test(own);
  }
  return { lines: out, code };
}
