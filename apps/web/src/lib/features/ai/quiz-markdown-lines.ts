/**
 * The lines of quiz Markdown as CommonMark reads them, for `quiz-markdown.ts` and
 * `quiz-list-details.ts`: fences, indented code, code spans and `<summary>` spans,
 * and the `<details>` tags outside them.
 */
import { isEscaped, tagNamedAt, tagsIn } from '$lib/logic/markdown-html.ts';

export interface Fence {
  ch: string;
  len: number;
}

export type LineSegment = { kind: 'text' | 'code' | 'summary'; text: string };

const FENCE_OPEN = /^ {0,3}(`{3,}|~{3,})(.*)$/;
const FENCE_CLOSE = /^ {0,3}(`{3,}|~{3,})[ \t]*$/;
export const ATX_HEADING_OR_HR = /^ {0,3}(?:#{1,6}(?:[ \t]+.*|[ \t]*)|(?:[-*_][ \t]*){3,})$/;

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
  if (!line.toLowerCase().includes('<details')) return false;
  return tokenizeLine(line).some(
    (seg) =>
      seg.kind === 'text' &&
      [...tagsIn(seg.text)].some(
        (tag) => tag.name === 'details' && !tag.closing && !isEscaped(seg.text, tag.start),
      ),
  );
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

/**
 * Where a summary that opens at `start` ends, past its `</summary>`; -1 for none. A
 * search goes the same way from each place it passes, so `fruitless` keeps the places
 * one found no end from, and a later search stops at them: a line costs what it holds,
 * however many of its summaries never end.
 */
function findSummaryEnd(text: string, start: number, fruitless: Set<number>): number {
  const open = tagNamedAt(text, start, 'summary');
  if (!open) return -1;
  const passed: number[] = [];
  let pos = open.end;
  while (pos < text.length && !fruitless.has(pos)) {
    passed.push(pos);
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
      const close = tagNamedAt(text, pos, 'summary', true);
      if (close) return close.end;
    }
    pos += 1;
  }
  for (const place of passed) fruitless.add(place);
  return -1;
}

export function tokenizeLine(line: string): LineSegment[] {
  const segments: LineSegment[] = [];
  const fruitless = new Set<number>();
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
      const summaryEnd = findSummaryEnd(line, i, fruitless);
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
