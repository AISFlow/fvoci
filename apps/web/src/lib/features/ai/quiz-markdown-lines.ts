/**
 * The lines of quiz Markdown as CommonMark reads them, for `quiz-markdown.ts` and
 * `quiz-list-details.ts`: fences, indented code, code spans and `<summary>` spans,
 * and the `<details>` tags outside them.
 */

export interface Fence {
  ch: string;
  len: number;
}

export type LineSegment = { kind: 'text' | 'code' | 'summary'; text: string };

const FENCE_OPEN = /^ {0,3}(`{3,}|~{3,})(.*)$/;
const FENCE_CLOSE = /^ {0,3}(`{3,}|~{3,})[ \t]*$/;
export const DETAILS_OPEN_LINE = /^ {0,3}<details(?:\s[^>]*)?>/i;
const DETAILS_OPEN_ANY = /<details(?:\s[^>]*)?>/gi;
export const ATX_HEADING_OR_HR = /^ {0,3}(?:#{1,6}(?:[ \t]+.*|[ \t]*)|(?:[-*_][ \t]*){3,})$/;
const SUMMARY_OPEN_AT = /^<summary(?:\s[^>]*)?>/i;
export const SUMMARY_CLOSE_AT = /^<\/summary\s*>/i;

/** CommonMark §2.2 / §4.4: non-blank line indented by at least 4 columns (tabs expand to 4). */
export function hasCodeIndent(line: string): boolean {
  if (line.trim() === '') return false;
  let col = 0;
  for (let i = 0; i < line.length && col < 4; i += 1) {
    const ch = line[i];
    if (ch === ' ') col += 1;
    else if (ch === '\t') col += 4 - (col % 4);
    else return false;
  }
  return col >= 4;
}

export function lineHasActiveDetails(line: string): boolean {
  if (!/<details\b/i.test(line)) return false;
  for (const seg of tokenizeLine(line)) {
    if (seg.kind !== 'text') continue;
    DETAILS_OPEN_ANY.lastIndex = 0;
    let match: RegExpExecArray | null;
    while ((match = DETAILS_OPEN_ANY.exec(seg.text)) !== null) {
      if (!isEscaped(seg.text, match.index)) return true;
    }
  }
  return false;
}

export function parseFenceOpener(line: string): Fence | undefined {
  const match = FENCE_OPEN.exec(line);
  if (!match?.[1]) return undefined;
  const marker = match[1];
  const ch = marker[0] ?? '';
  const info = match[2] ?? '';
  // CommonMark §4.5: info strings for backtick code blocks cannot contain backticks.
  if (ch === '`' && info.includes('`')) return undefined;
  return { ch, len: marker.length };
}

export function isFenceCloser(line: string, fence: Fence): boolean {
  const match = FENCE_CLOSE.exec(line);
  if (!match?.[1]) return false;
  const marker = match[1];
  return marker.startsWith(fence.ch) && marker.length >= fence.len;
}

export function isEscaped(text: string, index: number): boolean {
  let slashes = 0;
  for (let i = index - 1; i >= 0 && text[i] === '\\'; i -= 1) slashes += 1;
  return slashes % 2 === 1;
}

function findCodeSpanEnd(text: string, start: number): number {
  let tickLen = 0;
  while (text[start + tickLen] === '`') tickLen += 1;
  let pos = start + tickLen;
  while (pos < text.length) {
    if (text[pos] === '`') {
      let closeLen = 0;
      while (text[pos + closeLen] === '`') closeLen += 1;
      if (closeLen === tickLen) return pos + closeLen;
      pos += closeLen;
      continue;
    }
    pos += 1;
  }
  return -1;
}

function findSummaryEnd(text: string, start: number): number {
  const open = SUMMARY_OPEN_AT.exec(text.slice(start));
  if (!open) return -1;
  let pos = start + open[0].length;
  while (pos < text.length) {
    if (text[pos] === '`' && !isEscaped(text, pos)) {
      const codeEnd = findCodeSpanEnd(text, pos);
      if (codeEnd !== -1) {
        pos = codeEnd;
        continue;
      }
      while (text[pos] === '`') pos += 1;
      continue;
    }
    if (text[pos] === '<' && !isEscaped(text, pos)) {
      const close = SUMMARY_CLOSE_AT.exec(text.slice(pos));
      if (close) return pos + close[0].length;
    }
    pos += 1;
  }
  return -1;
}

export function tokenizeLine(line: string): LineSegment[] {
  const segments: LineSegment[] = [];
  let plainStart = 0;
  let i = 0;

  const flushPlain = (end: number): void => {
    if (end > plainStart) segments.push({ kind: 'text', text: line.slice(plainStart, end) });
  };

  while (i < line.length) {
    if (line[i] === '`' && !isEscaped(line, i)) {
      const codeEnd = findCodeSpanEnd(line, i);
      if (codeEnd !== -1) {
        flushPlain(i);
        segments.push({ kind: 'code', text: line.slice(i, codeEnd) });
        i = codeEnd;
        plainStart = i;
        continue;
      }
      while (line[i] === '`') i += 1;
      continue;
    }
    if (line[i] === '<' && !isEscaped(line, i)) {
      const summaryEnd = findSummaryEnd(line, i);
      if (summaryEnd !== -1) {
        flushPlain(i);
        segments.push({ kind: 'summary', text: line.slice(i, summaryEnd) });
        i = summaryEnd;
        plainStart = i;
        continue;
      }
    }
    i += 1;
  }

  flushPlain(line.length);
  return segments;
}
