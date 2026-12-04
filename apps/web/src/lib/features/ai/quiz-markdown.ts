/**
 * Normalizes LLM-generated self-check quiz Markdown so every `<details>` block
 * parses cleanly into independent Tiptap `details` + `detailsSummary` +
 * `detailsContent` nodes (`markdown.ts`), even when the model wraps output in an
 * outer code fence or omits blank lines between adjacent `<details>` blocks. An
 * answer nested in a numbered question's list entry comes out of the list as a
 * toggle of its own (`quiz-list-details.ts`).
 */

import { hoistListDetails } from './quiz-list-details.ts';
import {
  ATX_HEADING_OR_HR,
  DETAILS_OPEN_LINE,
  SUMMARY_CLOSE_AT,
  hasCodeIndent,
  isEscaped,
  isFenceCloser,
  lineHasActiveDetails,
  parseFenceOpener,
  tokenizeLine,
  type Fence,
} from './quiz-markdown-lines.ts';

interface OutLine {
  text: string;
  fenced: boolean;
}

const DETAILS_CLOSE_LINE = /^ {0,3}<\/details\s*>$/i;
const SUMMARY_CLOSE_END = /(?<=(?:^|[^\\])(?:\\\\)*)<\/summary\s*>[ \t]*$/i;
const INLINE_TAG = /<details(?:\s[^>]*)?>|<\/details\s*>|<\/summary\s*>/gi;

function trimBlankLines(text: string): string {
  let start = 0;
  let lineStart = 0;
  while (start < text.length) {
    const ch = text[start];
    if (ch === ' ' || ch === '\t') {
      start += 1;
    } else if (ch === '\n') {
      start += 1;
      lineStart = start;
    } else {
      break;
    }
  }
  if (start >= text.length) return '';
  let end = text.length;
  let lineEnd = text.length;
  while (end > lineStart) {
    const ch = text[end - 1];
    if (ch === ' ' || ch === '\t') {
      end -= 1;
    } else if (ch === '\n') {
      end -= 1;
      lineEnd = end;
    } else {
      break;
    }
  }
  return text.slice(lineStart, lineEnd);
}

function findBlankRunEnd(lines: readonly string[], start: number): number {
  let end = start;
  while (end < lines.length && (lines[end] ?? '').trim() === '') end += 1;
  return end;
}

function hasActiveDetailsOutsideCode(text: string): boolean {
  const lines = text.split('\n');
  let fence: Fence | undefined;
  let inIndentedCode = false;
  let inParagraph = false;

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i] ?? '';
    if (fence !== undefined) {
      if (isFenceCloser(line, fence)) fence = undefined;
      continue;
    }
    if (inIndentedCode) {
      if (line.trim() === '') {
        const runEnd = findBlankRunEnd(lines, i + 1);
        if (runEnd < lines.length && hasCodeIndent(lines[runEnd] ?? '')) {
          i = runEnd;
        } else {
          inIndentedCode = false;
          i = runEnd - 1;
        }
        continue;
      }
      if (hasCodeIndent(line)) continue;
      inIndentedCode = false;
    }
    const opener = parseFenceOpener(line);
    if (opener !== undefined) {
      fence = opener;
      inParagraph = false;
      continue;
    }
    if (line.trim() === '') {
      inParagraph = false;
      continue;
    }
    if (hasCodeIndent(line) && !inParagraph) {
      inIndentedCode = true;
      continue;
    }
    if (lineHasActiveDetails(line)) return true;
    inParagraph = !ATX_HEADING_OR_HR.test(line);
  }
  return false;
}

function unwrapOuterFence(text: string): string {
  const lines = text.split('\n');
  if (lines.length < 2) return text;
  const outer = parseFenceOpener(lines[0] ?? '');
  if (!outer) return text;

  const stack: Fence[] = [outer];
  for (let i = 1; i < lines.length; i += 1) {
    const line = lines[i] ?? '';
    const top = stack.at(-1);
    if (!top) return text;
    if (isFenceCloser(line, top)) {
      stack.pop();
      if (stack.length === 0 && i < lines.length - 1) return text;
      continue;
    }
    const nested = parseFenceOpener(line);
    if (nested) stack.push(nested);
  }

  if (stack.length !== 0) return text;
  const inner = trimBlankLines(lines.slice(1, -1).join('\n'));
  // A toggle in a list entry's content is the entry's, not indented code.
  const read = hoistListDetails(inner.split('\n')).lines.join('\n');
  return hasActiveDetailsOutsideCode(read) ? inner : text;
}

function splitInlineDetailsTags(line: string): string[] {
  if (!/<\/?(?:details|summary)\b/i.test(line)) return [line];
  const segments = tokenizeLine(line);
  const lines: string[] = [];
  let current = '';
  let trimLeading = false;

  const flushCurrent = (): void => {
    const trimmed = current.trimEnd();
    if (trimmed !== '') lines.push(trimmed);
    current = '';
  };

  const ensureBlank = (): void => {
    if (lines.length > 0 && lines.at(-1) !== '') lines.push('');
  };

  for (const seg of segments) {
    if (seg.kind === 'code') {
      trimLeading = false;
      current += seg.text;
      continue;
    }
    if (seg.kind === 'summary') {
      flushCurrent();
      lines.push(seg.text);
      ensureBlank();
      trimLeading = true;
      continue;
    }

    INLINE_TAG.lastIndex = 0;
    let cursor = 0;
    let match: RegExpExecArray | null;
    while ((match = INLINE_TAG.exec(seg.text)) !== null) {
      if (isEscaped(seg.text, match.index)) continue;
      let before = seg.text.slice(cursor, match.index);
      if (trimLeading) before = before.replace(/^[ \t]+/, '');
      current += before;

      const tag = match[0];
      if (SUMMARY_CLOSE_AT.test(tag)) {
        current += tag;
        flushCurrent();
        ensureBlank();
      } else {
        flushCurrent();
        ensureBlank();
        lines.push(tag);
        if (DETAILS_CLOSE_LINE.test(tag)) ensureBlank();
      }
      trimLeading = true;
      cursor = match.index + tag.length;
    }

    let tail = seg.text.slice(cursor);
    if (trimLeading) {
      tail = tail.replace(/^[ \t]+/, '');
      if (tail !== '') trimLeading = false;
    }
    current += tail;
  }

  flushCurrent();
  return lines;
}

function collapseOutsideFences(entries: readonly OutLine[]): string {
  let start = 0;
  while (start < entries.length && !entries[start]?.fenced && entries[start]?.text.trim() === '') {
    start += 1;
  }
  let end = entries.length;
  while (end > start && !entries[end - 1]?.fenced && entries[end - 1]?.text.trim() === '') {
    end -= 1;
  }

  const result: string[] = [];
  let prevOutsideBlank = false;
  for (let i = start; i < end; i += 1) {
    const entry = entries[i];
    if (!entry) continue;
    if (entry.fenced) {
      prevOutsideBlank = false;
      result.push(entry.text);
      continue;
    }
    const isBlank = entry.text.trim() === '';
    if (isBlank) {
      if (!prevOutsideBlank) result.push('');
      prevOutsideBlank = true;
    } else {
      prevOutsideBlank = false;
      result.push(entry.text);
    }
  }
  return result.join('\n');
}

function appendNormalizedDetailsLine(out: OutLine[], rawLine: string): boolean {
  let inParagraph = false;
  for (const part of splitInlineDetailsTags(rawLine)) {
    if (part === '') {
      inParagraph = false;
      out.push({ text: '', fenced: false });
      continue;
    }
    const prev = out.at(-1);
    const isDetailsBoundary = DETAILS_OPEN_LINE.test(part) || DETAILS_CLOSE_LINE.test(part);
    if (isDetailsBoundary && prev !== undefined && prev.text.trim() !== '') {
      out.push({ text: '', fenced: false });
    }
    out.push({ text: part, fenced: false });
    if (SUMMARY_CLOSE_END.test(part) || DETAILS_CLOSE_LINE.test(part)) {
      out.push({ text: '', fenced: false });
      inParagraph = false;
    } else {
      inParagraph = !isDetailsBoundary && !ATX_HEADING_OR_HR.test(part);
    }
  }
  return inParagraph;
}

/**
 * Ensures `<details>` quiz blocks are unwrapped from accidental outer fences and
 * separated by blank lines outside code blocks so `readMarkdown` creates one
 * collapsible `details` node per question.
 */
export function normalizeQuizMarkdown(raw: string): string {
  const cleaned = unwrapOuterFence(trimBlankLines(raw.replace(/\r\n?/g, '\n')));
  if (!/<details(?:\s[^>]*)?>/i.test(cleaned)) return cleaned;

  const { lines, code } = hoistListDetails(cleaned.split('\n'));
  const out: OutLine[] = [];
  let fence: Fence | undefined;
  let inIndentedCode = false;
  let inParagraph = false;

  for (let i = 0; i < lines.length; i += 1) {
    const rawLine = lines[i] ?? '';
    if (fence !== undefined) {
      if (isFenceCloser(rawLine, fence)) fence = undefined;
      out.push({ text: rawLine, fenced: true });
      continue;
    }
    if (code.has(i)) {
      // Code of a fence in a list entry, kept as it is.
      inParagraph = false;
      out.push({ text: rawLine, fenced: true });
      continue;
    }
    if (inIndentedCode) {
      if (rawLine.trim() === '') {
        const runEnd = findBlankRunEnd(lines, i + 1);
        if (runEnd < lines.length && hasCodeIndent(lines[runEnd] ?? '')) {
          for (let k = i; k < runEnd; k += 1) {
            out.push({ text: lines[k] ?? '', fenced: true });
          }
          i = runEnd - 1;
          continue;
        }
        inIndentedCode = false;
        inParagraph = false;
        out.push({ text: '', fenced: false });
        i = runEnd - 1;
        continue;
      }
      if (hasCodeIndent(rawLine)) {
        out.push({ text: rawLine, fenced: true });
        continue;
      }
      inIndentedCode = false;
    }
    const opener = parseFenceOpener(rawLine);
    if (opener !== undefined) {
      fence = opener;
      inParagraph = false;
      out.push({ text: rawLine, fenced: true });
      continue;
    }
    if (rawLine.trim() === '') {
      inParagraph = false;
      out.push({ text: '', fenced: false });
      continue;
    }
    if (hasCodeIndent(rawLine) && !inParagraph) {
      const prev = out.at(-1);
      if (prev !== undefined && prev.text.trim() !== '') out.push({ text: '', fenced: false });
      inIndentedCode = true;
      out.push({ text: rawLine, fenced: true });
      continue;
    }
    inParagraph = appendNormalizedDetailsLine(out, rawLine);
  }

  return collapseOutsideFences(out);
}
