/**
 * The studio's work on text grows with the text, never with its square: a
 * run of spaces or tabs a filing or a reader's typing holds is cleaned, read
 * out of markup and escaped for Markdown at once, and a filing of tens of
 * thousands of short notes (a table of contents written out, a mangled
 * export) is cut into sections in one pass. Each bound below is far over
 * what the linear work takes and far under what a square of it would.
 */
import { describe, expect, it } from 'vitest';

import { tokensOf } from '../../../src/lib/features/filing-compare/compare/redline.ts';
import { cleanText } from '../../../src/lib/features/filing-compare/parse/clean.ts';
import {
  MAX_SECTIONS,
  MAX_TEXT_CHARS,
} from '../../../src/lib/features/filing-compare/parse/limits.ts';
import { markupText } from '../../../src/lib/features/filing-compare/parse/markup.ts';
import {
  readFiling,
  type ChosenFile,
} from '../../../src/lib/features/filing-compare/parse/read.ts';
import { segment } from '../../../src/lib/features/filing-compare/parse/segment.ts';
import { escapeMarkdown } from '../../../src/lib/features/filing-compare/report/markdown.ts';
import { zip } from '../../support/viewer-files.ts';

/** How long `run` took, in milliseconds. */
function timed(run: () => unknown): number {
  const started = performance.now();
  run();
  return performance.now() - started;
}

/** A run long enough that its square takes many seconds, while the run itself takes a moment. */
const RUN = 100_000;
/** Notes enough that comparing each with every later one takes seconds. */
const NOTES = 40_000;
/** Far over what the linear work takes, on a busy machine, and far under its square. */
const BOUND = 1000;

describe('a long run of white space', () => {
  it('is cleaned from the ends of lines at once', () => {
    let cleaned = '';
    expect(
      timed(() => (cleaned = cleanText(`${' '.repeat(RUN)}a\nb${'\t '.repeat(RUN)}`))),
    ).toBeLessThan(BOUND);
    expect(cleaned).toBe('a\nb');
  });

  it('of tabs is read out of markup at once', () => {
    let read = '';
    const markup = `<w:p>${'<w:tab/>'.repeat(RUN)}<w:t>a</w:t></w:p><w:p><w:t>b</w:t></w:p>`;
    expect(timed(() => (read = markupText(markup)))).toBeLessThan(BOUND);
    expect(read).toBe('a\n\nb');
  });

  it('of tabs in a Word document of a few hundred bytes is read at once', async () => {
    const xml = `<w:document><w:body><w:p>${'<w:tab/>'.repeat(RUN)}<w:t>a</w:t></w:p></w:body></w:document>`;
    const docx = zip([{ name: 'word/document.xml', data: Buffer.from(xml) }]);
    expect(docx.byteLength).toBeLessThan(2048);
    const file: ChosenFile = {
      name: 'tabs.docx',
      size: docx.byteLength,
      arrayBuffer: () => Promise.resolve(Uint8Array.from(docx).buffer),
    };
    const started = performance.now();
    expect(await readFiling(file)).toEqual({ ok: true, text: 'a' });
    expect(performance.now() - started).toBeLessThan(1.5 * BOUND);
  });

  it('is escaped for Markdown at once', () => {
    let escaped = '';
    expect(
      timed(() => (escaped = escapeMarkdown(`${' '.repeat(RUN)}a ${'\n '.repeat(RUN)}b`))),
    ).toBeLessThan(BOUND);
    expect(escaped).toBe('a b');
  });
});

describe('a filing of many short notes', () => {
  it('is cut into sections in one pass, the repeated lines of contents joined once', () => {
    const notes = Array.from(
      { length: NOTES },
      (_, at) => `Note ${String((at % 999) + 1)}. Short\nx`,
    ).join('\n');
    let sections = 0;
    let preamble = '';
    expect(
      timed(() => {
        const cut = segment(`Annual report of the company\n${notes}`);
        sections = cut.sections.length;
        preamble = cut.sections[0]?.body ?? '';
      }),
    ).toBeLessThan(3 * BOUND);
    // The preamble and the last of each of the 999 notes, held to the most a filing is cut into;
    // every earlier line of contents joined to the preamble.
    expect(sections).toBe(MAX_SECTIONS);
    expect(preamble.split('\n').filter((line) => line === 'x')).toHaveLength(NOTES - 999);
  });
});

describe('a long run of marks', () => {
  it('is cut into sentences at once, and as it was before', () => {
    const dots = `a${'.'.repeat(20_000)}x`;
    let tokens: string[] = [];
    // The least of a few runs, the first warming up: its square took a second.
    const runs = Array.from({ length: 5 }, () =>
      timed(() => (tokens = tokensOf(dots, 'sentence'))),
    );
    expect(Math.min(...runs)).toBeLessThan(10);
    expect(tokens).toEqual([dots]);
    const cut = (text: string) => tokensOf(text, 'sentence');
    expect(cut('. .')).toEqual(['. .']);
    expect(cut('.... ')).toEqual(['....', ' ']);
    expect(cut('a.. .')).toEqual(['a..', ' ', '.']);
    expect(cut('...\n.')).toEqual(['...', '\n', '.']);
    expect(cut('U.S. GAAP applies. 매출은 늘었다.\n\nNext!')).toEqual([
      'U.S.',
      ' ',
      'GAAP applies.',
      ' ',
      '매출은 늘었다.',
      '\n\n',
      'Next!',
    ]);
  });
});

describe('a table of cells spanning many columns and rows', () => {
  it('is read at once, the tabs its spans add held to what a text may hold', () => {
    const cells = 300_000;
    const wide = `<table><tr>${'<td colspan="32">a</td>'.repeat(cells)}</tr></table>`;
    let read = '';
    expect(timed(() => (read = markupText(wide)))).toBeLessThan(3 * BOUND);
    // Each cell its letter and its tab, and the tabs past those at most `MAX_TEXT_CHARS`.
    expect(read.length).toBeLessThanOrEqual(2 * cells + MAX_TEXT_CHARS);
    expect(read.length).toBeGreaterThan(MAX_TEXT_CHARS);
    const tall = `<table><tr>${'<td rowspan="1000" colspan="32">a</td>'.repeat(RUN)}</tr>${'<tr><td>b</td></tr>'.repeat(RUN)}</table>`;
    expect(timed(() => (read = markupText(tall)))).toBeLessThan(3 * BOUND);
    // The columns covered from above are counted to 64: each row under them starts its cell there.
    const rows = read.split('\n');
    expect(rows[1]).toBe(`${'\t'.repeat(64)}b`);
    expect(rows.at(-1)).toBe('b');
  });
});
