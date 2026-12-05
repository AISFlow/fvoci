/**
 * The report of a comparison and its three files: what it holds in a file
 * and in a body's summary (the changes alone, no more rows than a body's
 * table takes), Markdown with a filing's text escaped and its key changes
 * as callouts, a Word package that is well-formed and marks text taken out
 * and written anew, and a Hangul package that rhwp opens and draws. Both
 * packages read back through the studio's own reader, and no part holds a
 * character XML forbids, whatever the filing held.
 */
import { HwpDocument } from '@rhwp/core';
import { SaxesParser } from 'saxes';
import { describe, expect, it } from 'vitest';

import { readMarkdown } from '../../../src/lib/editor/markdown-paste.ts';
import { MAX_TABLE_ROWS } from '../../../src/lib/editor/table-grid.ts';
import { validateDoc } from '../../../src/lib/editor/schema.ts';
import {
  compareFilings,
  type Comparison,
} from '../../../src/lib/features/filing-compare/compare/compare.ts';
import { readFiling } from '../../../src/lib/features/filing-compare/parse/read.ts';
import { BODY_SCOPE, bodySummary } from '../../../src/lib/features/filing-compare/report/body.ts';
import { reportDocx } from '../../../src/lib/features/filing-compare/report/docx.ts';
import { reportHwpx } from '../../../src/lib/features/filing-compare/report/hwpx.ts';
import {
  escapeMarkdown,
  reportMarkdown,
} from '../../../src/lib/features/filing-compare/report/markdown.ts';
import {
  buildReport,
  FILE_SCOPE,
  type Report,
} from '../../../src/lib/features/filing-compare/report/model.ts';
import { reportFile } from '../../../src/lib/features/filing-compare/report/output.ts';
import { escapeXml } from '$lib/logic/xml.ts';
import {
  SAMPLES,
  type SampleKind,
} from '../../../src/lib/features/filing-compare/samples/index.ts';
import { reportWords } from '../../../src/lib/features/filing-compare/words.ts';
import { listZipMembers, readZipMember } from '../../../tools/zip.ts';
import { startRhwp } from '../../support/hwp-files.ts';

const compared = (kind: SampleKind): Comparison =>
  compareFilings(
    {
      period: SAMPLES[kind].prior.period,
      source: SAMPLES[kind].prior.source,
      text: SAMPLES[kind].prior.text,
    },
    {
      period: SAMPLES[kind].current.period,
      source: SAMPLES[kind].current.source,
      text: SAMPLES[kind].current.text,
    },
  );

const fileReport = (kind: SampleKind): Report =>
  buildReport(compared(kind), reportWords(), FILE_SCOPE);

/** Parses `xml`, failing on anything not well-formed; gives the names of its elements. */
function elements(xml: string): string[] {
  const names: string[] = [];
  const parser = new SaxesParser({ xmlns: false });
  parser.on('opentag', (tag) => names.push(tag.name));
  parser.on('error', (error) => {
    throw error;
  });
  parser.write(xml).close();
  return names;
}

const chosen = (name: string, bytes: Uint8Array) => ({
  name,
  size: bytes.byteLength,
  arrayBuffer: () => Promise.resolve(Uint8Array.from(bytes).buffer),
});

/** A character of a code point, written so that no escape is in this file's text. */
const char = (code: number): string => String.fromCharCode(code);
/** Text a filing might hold that no body may: NUL, a control, a C1 control, a lone surrogate. */
const FORBIDDEN = `${char(0)}${char(0x1b)}${char(0x85)}${char(0xd800)}`;
/** What of it no XML part may hold: XML 1.0 allows DEL and the C1 controls. */
const XML_FORBIDDEN = `${char(0)}${char(0x1b)}${char(0xd800)}`;

describe('the report', () => {
  it('lists every section of a file with its status, its move and its signals', () => {
    const report = fileReport('dart');
    expect(report.title).toBe('Filing comparison: 제55기 → 제56기');
    expect(report.lines[0]).toBe(
      `Sources: ${SAMPLES.dart.prior.source} and ${SAMPLES.dart.current.source}`,
    );
    expect(report.matrix.head).toEqual(['Section', 'Status', 'Number moved', 'Risk signals']);
    expect(report.matrix.rows).toHaveLength(17);
    expect(report.matrix.rows).toContainEqual([
      '15. 특수관계자 거래',
      'Modified',
      '주석 14 → 15',
      'Contingencies and litigation, Related parties',
    ]);
    // Key changes with signals come first.
    expect(report.callouts[0]?.signals).not.toBe('');
    expect(report.callouts.at(-1)?.signals).toBe('');
    expect(report.lines).toContain(
      'Compared in the browser by fixed rules; check each change against the filings themselves.',
    );
  });

  it("gives a 10-K's figures with the two years, the change and the change in percent", () => {
    const report = fileReport('sec');
    expect(report.figures?.head).toEqual([
      'Section',
      'Item',
      'FY 2025',
      'FY 2026',
      'Change (Δ)',
      'Change (%)',
    ]);
    expect(report.figures?.rows.length).toBeGreaterThanOrEqual(3);
    for (const row of report.figures?.rows ?? []) expect(row[5]).toMatch(/^[+-]?\d[\d,.]*%$|^—$/);
    expect(report.matrix.rows).toContainEqual(expect.arrayContaining(['Note 11 → 12']));
  });

  it("holds the changes alone in a body's summary, no more rows than a body's table takes", () => {
    const summary = buildReport(compared('dart'), reportWords(), BODY_SCOPE);
    expect(summary.matrix.rows).toHaveLength(11);
    expect(summary.matrixNotes).toEqual(['6 unchanged sections are left out.']);
    const many = (year: number) =>
      Array.from(
        { length: 320 },
        (_, at) =>
          `Note ${String(at + 1)} — Matters of kind\nIn ${String(year)} matter ${String(at)} was ${String(at * year)}.`,
      ).join('\n');
    const large = compareFilings(
      { period: 'a', source: 'a', text: many(2025) },
      { period: 'b', source: 'b', text: many(2026) },
    );
    const capped = buildReport(large, reportWords(), BODY_SCOPE);
    expect(capped.matrix.rows).toHaveLength(MAX_TABLE_ROWS - 1);
    expect(capped.matrixNotes).toEqual([
      `${String(320 - MAX_TABLE_ROWS + 1)} more rows are in the downloaded report.`,
    ]);
    expect(capped.callouts.length).toBeLessThanOrEqual(BODY_SCOPE.callouts);
  });
});

describe('Markdown', () => {
  it("escapes a filing's text, on one line, so that it is never read as markup", () => {
    expect(escapeMarkdown('**a** | <b> [x](y) ~~z~~ # &lt; `c`\nnext')).toBe(
      '\\*\\*a\\*\\* \\| \\<b\\> \\[x\\](y) \\~\\~z\\~\\~ \\# \\&lt; \\`c\\` next',
    );
    expect(escapeMarkdown(`a${FORBIDDEN}b`)).toBe('ab');
  });

  it("reads into a body's blocks: a heading, the matrix, callouts that strike out and embolden", () => {
    const doc = readMarkdown(bodySummary(compared('dart'), reportWords()));
    expect(validateDoc({ type: 'doc', content: doc.content })).toEqual([]);
    const types = doc.content.map((node) => node.type);
    expect(types[0]).toBe('heading');
    expect(doc.content[0]?.attrs?.level).toBe(2);
    expect(types).toContain('table');
    expect(types).toContain('callout');
    const text = JSON.stringify(doc);
    expect(text).toContain('주석 14 → 15');
    expect(text).toContain('"type":"strike"');
    expect(text).toContain('"type":"bold"');
  });

  it('keeps text a filing wrote as markup as text', () => {
    const report = fileReport('sec');
    const tricky = { ...report, title: '<img src=x> **Q** &lt;tag&gt; | x' };
    const doc = readMarkdown(reportMarkdown(tricky));
    expect(JSON.stringify(doc.content[0])).toContain('<img src=x> **Q** &lt;tag&gt; | x');
  });
});

describe('Word', () => {
  const bytes = reportDocx(fileReport('dart'));

  it('is a package of well-formed parts, its tables headed on every page, its changes marked', () => {
    const archive = Buffer.from(bytes);
    const names = listZipMembers(archive);
    expect(names).toEqual(
      expect.arrayContaining([
        '[Content_Types].xml',
        '_rels/.rels',
        'word/document.xml',
        'word/styles.xml',
      ]),
    );
    for (const name of names) elements(readZipMember(archive, name).toString('utf8'));
    const xml = readZipMember(archive, 'word/document.xml').toString('utf8');
    expect(elements(xml).filter((name) => name === 'w:tbl').length).toBeGreaterThanOrEqual(1);
    expect(xml).toContain('<w:tblHeader/>');
    expect(xml).toContain('<w:strike/>');
    expect(xml).toContain('<w:u w:val="single"/>');
    expect(xml).not.toMatch(/w:color="[0-9A-Fa-f]{6}"/);
  });

  it('reads back, through the studio, as the report it was made of', async () => {
    const read = await readFiling(chosen('report.docx', bytes));
    if (!read.ok) throw new Error(read.problem);
    expect(read.text).toContain('Filing comparison: 제55기 → 제56기');
    expect(read.text).toContain('15. 특수관계자 거래\tModified\t주석 14 → 15');
  });

  it('holds no character XML forbids, whatever the filing held', () => {
    const report = { ...fileReport('dart'), title: `T${XML_FORBIDDEN}it${char(0x85)}le` };
    const xml = readZipMember(Buffer.from(reportDocx(report)), 'word/document.xml').toString(
      'utf8',
    );
    elements(xml);
    expect(xml).toContain(`>Tit${char(0x85)}le<`);
    expect(escapeXml(`a${XML_FORBIDDEN}<&>"'${char(0x7f)}${char(0x9f)}`)).toBe(
      `a&lt;&amp;&gt;&quot;&apos;${char(0x7f)}${char(0x9f)}`,
    );
  });
});

describe('Hangul', () => {
  const bytes = reportHwpx(fileReport('sec'));

  it('is an OCF package, `mimetype` first and stored, of well-formed parts', () => {
    const archive = Buffer.from(bytes);
    const names = listZipMembers(archive);
    expect(names[0]).toBe('mimetype');
    expect(readZipMember(archive, 'mimetype').toString('utf8')).toBe('application/hwp+zip');
    for (const name of names.slice(1)) elements(readZipMember(archive, name).toString('utf8'));
    const section = readZipMember(archive, 'Contents/section0.xml').toString('utf8');
    expect(section).toContain('repeatHeader="1"');
    expect(section).not.toMatch(/#(?!000000)[0-9A-Fa-f]{6}/);
  });

  it('opens in rhwp with its title and its tables drawn', () => {
    startRhwp();
    const document = new HwpDocument(bytes);
    try {
      expect(document.pageCount()).toBeGreaterThanOrEqual(1);
      const text = Array.from({ length: document.pageCount() }, (_, page) =>
        document.getPageText(page),
      ).join('\n');
      expect(text).toContain('Filing comparison: FY 2025 → FY 2026');
      expect(text).toContain('Key changes in wording');
    } finally {
      document.free();
    }
  });

  it('reads back, through the studio, as the report it was made of', async () => {
    const read = await readFiling(chosen('report.hwpx', bytes));
    if (!read.ok) throw new Error(read.problem);
    expect(read.text).toContain('Filing comparison: FY 2025 → FY 2026');
    expect(read.text).toContain('Note 11 → 12');
  });
});

describe('the files saved', () => {
  it('are of their types', () => {
    const report = fileReport('dart');
    expect(reportFile('md', report).type).toBe('text/markdown;charset=utf-8');
    expect(reportFile('docx', report).type).toBe(
      'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    );
    expect(reportFile('hwpx', report).type).toBe('application/hwp+zip');
  });
});

describe('what the first round of review found', () => {
  /** Every text of a document, joined; and whether any of it is a link. */
  const textOf = (node: unknown): string => {
    if (!node || typeof node !== 'object') return '';
    const { text, content } = node as { text?: string; content?: unknown[] };
    return `${text ?? ''}${(content ?? []).map(textOf).join('')}`;
  };

  it('never makes a link of an address, a site or a mail address a filing writes', () => {
    const tricky =
      'Visit https://evil.example/phish or www.evil.example or WWW.X.EXAMPLE, mail a@b.com, ' +
      '[x](https://evil.example), ![i](https://evil.example/p.png), ftp://f.example or _www.y.example';
    const report = fileReport('sec');
    const doc = readMarkdown(
      reportMarkdown({
        ...report,
        title: tricky,
        matrix: { head: report.matrix.head, rows: [[tricky, 'Modified', '', '']] },
        callouts: [
          {
            title: tricky,
            signals: '',
            status: 'modified',
            removed: [tricky],
            added: [tricky],
            renamed: undefined,
          },
        ],
      }),
    );
    expect(JSON.stringify(doc)).not.toContain('"type":"link"');
    expect(textOf(doc.content[0])).toBe(tricky);
    const table = doc.content.find((node) => node.type === 'table');
    expect(textOf(table)).toContain(tricky);
  });

  it("puts a note's new heading into the key changes and every file, though its text is the same", async () => {
    const body = 'We recognize revenue when control of the goods passes to the customer.';
    const leases = 'Note 4 — Leases\nWe lease our offices and warehouses for ten years.';
    const comparison = compareFilings(
      { period: 'FY 2025', source: 'a', text: `Note 3 — Revenue\n${body}\n${leases}` },
      {
        period: 'FY 2026',
        source: 'b',
        text: `Note 3 — Revenue from contracts with customers\n${body}\n${leases}`,
      },
    );
    const report = buildReport(comparison, reportWords(), FILE_SCOPE);
    expect(report.callouts).toHaveLength(1);
    expect(report.callouts[0]).toMatchObject({
      renamed: { from: 'Note 3 — Revenue', to: 'Note 3 — Revenue from contracts with customers' },
      removed: [],
      added: [],
    });
    const markdown = reportMarkdown(report);
    expect(markdown).toContain(
      '> Heading changed: ~~Note 3 — Revenue~~ → **Note 3 — Revenue from contracts with customers**',
    );
    const docx = await readFiling(chosen('report.docx', reportDocx(report)));
    const hwpx = await readFiling(chosen('report.hwpx', reportHwpx(report)));
    for (const read of [docx, hwpx]) {
      if (!read.ok) throw new Error(read.problem);
      expect(read.text).toContain(
        'Heading changed: Note 3 — Revenue → Note 3 — Revenue from contracts with customers',
      );
    }
  });

  it("labels each figure with its own table's unit", () => {
    const comparison = compareFilings(
      {
        period: 'FY 2025',
        source: 'a',
        text: 'Note 5 — Sales\n(단위: 천원)\n매출액\t120,000\n(단위: 원)\n주당배당금\t500\nNote 6 — Leases\nOffices.',
      },
      {
        period: 'FY 2026',
        source: 'b',
        text: 'Note 5 — Sales\n(단위: 백만원)\n매출액\t150\n(단위: 원)\n주당배당금\t600\nNote 6 — Leases\nOffices.',
      },
    );
    expect(buildReport(comparison, reportWords(), FILE_SCOPE).figures?.rows).toEqual([
      ['Note 5 — Sales (천원 → 백만원)', '매출액', '120,000', '150', '+30', '+25.0%'],
      ['Note 5 — Sales (원)', '주당배당금', '500', '600', '+100', '+20.0%'],
    ]);
  });

  it('writes a percentage with its sign in the figures, and its change in points', () => {
    const rows = fileReport('sec').figures?.rows ?? [];
    const margin = rows.find((row) => row[1] === 'Operating margin');
    expect(margin?.slice(1)).toEqual(['Operating margin', '14.2%', '12.9%', '-1.3pp', '-9.2%']);
  });
});
