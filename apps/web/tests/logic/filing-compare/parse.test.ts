/**
 * How the filing studio reads a filing: pasted text and every kind of file
 * it takes (HTML, XML, `.docx`, `.hwpx`) into clean text, the bounds it
 * holds before reading (the file's size, what a package says it unpacks
 * to) and while reading (a part unpacking past what it says), and how the
 * text is cut into sections: DART's notes and KAM, a 10-K's items, notes
 * and CAMs, a filing's own headings, or its paragraphs.
 */
import { describe, expect, it, vi } from 'vitest';

import { cleanText } from '../../../src/lib/features/filing-compare/parse/clean.ts';
import { decodeBytes } from '../../../src/lib/features/filing-compare/parse/decode.ts';
import { referenced } from '../../../src/lib/features/filing-compare/parse/entities.ts';
import { headingOf } from '../../../src/lib/features/filing-compare/parse/headings.ts';
import {
  MAX_FILE_BYTES,
  MAX_PACKAGE_PARTS,
  MAX_SECTIONS,
  MAX_TEXT_CHARS,
} from '../../../src/lib/features/filing-compare/parse/limits.ts';
import { markupText } from '../../../src/lib/features/filing-compare/parse/markup.ts';
import {
  readFiling,
  textResult,
  type ChosenFile,
} from '../../../src/lib/features/filing-compare/parse/read.ts';
import { segment } from '../../../src/lib/features/filing-compare/parse/segment.ts';
import { SAMPLES } from '../../../src/lib/features/filing-compare/samples/index.ts';
import { zip, type ZipMember } from '../../support/viewer-files.ts';

/** A file of `bytes` named `name`, saying it is `size` bytes long. */
function file(name: string, bytes: Uint8Array | string, size?: number): ChosenFile {
  const data = typeof bytes === 'string' ? new TextEncoder().encode(bytes) : bytes;
  return {
    name,
    size: size ?? data.byteLength,
    // A copy of its own: a Buffer's `buffer` is the pool it was cut from.
    arrayBuffer: () => Promise.resolve(Uint8Array.from(data).buffer),
  };
}

const xmlPart = (name: string, xml: string, extra: Partial<ZipMember> = {}): ZipMember => ({
  name,
  data: Buffer.from(xml, 'utf8'),
  ...extra,
});

const DOCUMENT_XML =
  '<?xml version="1.0"?><w:document xmlns:w="w"><w:body>' +
  '<w:p><w:r><w:t>주석 14. 특수관계자 거래</w:t></w:r></w:p>' +
  '<w:p><w:r><w:t xml:space="preserve">당기 매출 </w:t></w:r><w:r><w:t>1,200</w:t></w:r></w:p>' +
  '<w:tbl><w:tr><w:tc><w:p><w:r><w:t>구분</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>금액</w:t></w:r></w:p></w:tc></w:tr></w:tbl>' +
  '<w:p><w:del><w:r><w:delText>지운 글</w:delText></w:r></w:del><w:r><w:instrText>PAGE</w:instrText></w:r></w:p>' +
  '</w:body></w:document>';

/** The text of `DOCUMENT_XML`: no deleted text, no field code. */
const WORD_TEXT = '주석 14. 특수관계자 거래\n\n당기 매출 1,200\n\n구분\t금액';

const sectionXml = (text: string): string =>
  `<?xml version="1.0"?><hs:sec xmlns:hs="s" xmlns:hp="p"><hp:p><hp:run><hp:t>${text}</hp:t></hp:run></hp:p></hs:sec>`;

describe('text', () => {
  it('keeps no control character, NUL, zero-width mark or odd space, and at most one empty line', () => {
    const char = (code: number) => String.fromCodePoint(code);
    const lone = String.fromCharCode(0xd800);
    const raw = `A${char(0)}B${char(7)}\r\nC${char(0x200b)} D${char(0xa0)}E${char(0x3000)}F   \r\n\n\n\n G${char(0x202e)}${char(0x85)} ${lone}`;
    expect(cleanText(raw)).toBe('AB\nC D E F\n\n G');
  });

  it('refuses text past the limit, and text with nothing in it', () => {
    expect(textResult('  \n\t ')).toEqual({ ok: false, problem: 'empty' });
    expect(textResult('a'.repeat(MAX_TEXT_CHARS + 1))).toEqual({ ok: false, problem: 'too-large' });
    expect(textResult('a'.repeat(2 * MAX_TEXT_CHARS + 1))).toEqual({
      ok: false,
      problem: 'too-large',
    });
  });

  it('is read from UTF-8, UTF-16 with its mark, a declared encoding, or EUC-KR', () => {
    expect(decodeBytes(new TextEncoder().encode('공시 주석'))).toBe('공시 주석');
    expect(decodeBytes(new Uint8Array([0xff, 0xfe, 0xf5, 0xac, 0xdc, 0xc2]))).toBe('공시');
    expect(decodeBytes(new Uint8Array([0xfe, 0xff, 0xac, 0xf5, 0xc2, 0xdc]))).toBe('공시');
    const eucKr = new Uint8Array([0xb0, 0xf8, 0xbd, 0xc3]);
    expect(decodeBytes(eucKr)).toBe('공시');
    const latin = new Uint8Array([
      ...new TextEncoder().encode('<meta charset="windows-1252">'),
      0xe9,
    ]);
    expect(decodeBytes(latin)).toBe('<meta charset="windows-1252">é');
  });
});

describe('markup', () => {
  it('reads HTML as paragraphs, a table as rows of cells parted by tabs, nothing of scripts, styles or comments', () => {
    const html =
      '<html><head><title>x</title><style>p{}</style></head><body>' +
      '<h2>Note 11 &mdash; Contingencies</h2><p>We are a party to <b>legal</b>&nbsp;proceedings.' +
      '<script>alert("<p>no</p>")</script><!-- <p>hidden</p> --></p>' +
      '<table><tr><th>Segment</th><td>2025<td>2026</tr><tr><td><p>Energy</p><p>Systems</p></td><td>(1,200)</td><td>&#x2013;</td></tr></table>' +
      '<p>A &amp; B &unknown; &#0; &#x110000;</p><div unclosed="a > b">tail';
    expect(cleanText(markupText(html))).toBe(
      [
        'Note 11 — Contingencies',
        '',
        'We are a party to legal proceedings.',
        '',
        'Segment\t2025\t2026',
        'Energy Systems\t(1,200)\t–',
        '',
        'A & B &unknown; &#0; &#x110000;',
        '',
        'tail',
      ].join('\n'),
    );
  });

  it('reads XML with CDATA, and drops text a Word document deleted or used as a field code', () => {
    expect(cleanText(markupText('<a><![CDATA[x < y]]></a><b>z</b>'))).toBe('x < yz');
    const text = cleanText(markupText(DOCUMENT_XML));
    expect(text).toBe(WORD_TEXT);
    expect(cleanText(markupText('a<br>b<br/>c'))).toBe('a\nb\nc');
  });
});

describe('a file', () => {
  it('is refused before it is read when it is too large or of a kind not taken', async () => {
    const large = file('filing.txt', 'x', MAX_FILE_BYTES + 1);
    const read = vi.spyOn(large, 'arrayBuffer');
    expect(await readFiling(large)).toEqual({ ok: false, problem: 'too-large' });
    expect(read).not.toHaveBeenCalled();
    expect(await readFiling(file('filing.pdf', 'x'))).toEqual({
      ok: false,
      problem: 'unsupported',
    });
    expect(await readFiling(file('filing', 'x'))).toEqual({ ok: false, problem: 'unsupported' });
    const broken = file('a.txt', 'x');
    broken.arrayBuffer = () => Promise.reject(new Error('gone'));
    expect(await readFiling(broken)).toEqual({ ok: false, problem: 'unreadable' });
  });

  it('is read as text, HTML or XML by its extension', async () => {
    expect(await readFiling(file('a.TXT', '<p>kept</p>'))).toEqual({
      ok: true,
      text: '<p>kept</p>',
    });
    expect(await readFiling(file('a.htm', '<p>one</p><p>two</p>'))).toEqual({
      ok: true,
      text: 'one\n\ntwo',
    });
    expect(await readFiling(file('a.xml', '<r><p>x</p></r>'))).toEqual({ ok: true, text: 'x' });
    expect(await readFiling(file('a.md', '   '))).toEqual({ ok: false, problem: 'empty' });
  });

  it('reads a Word document from its document part', async () => {
    const docx = zip([
      xmlPart('word/styles.xml', '<x/>'),
      xmlPart('word/document.xml', DOCUMENT_XML),
    ]);
    expect(await readFiling(file('report.docx', docx))).toEqual({ ok: true, text: WORD_TEXT });
    const missing = zip([xmlPart('word/styles.xml', '<x/>')]);
    expect(await readFiling(file('report.docx', missing))).toEqual({
      ok: false,
      problem: 'unreadable',
    });
  });

  it('reads a Hangul document from its sections, in their order', async () => {
    const hwpx = zip([
      xmlPart('mimetype', 'application/hwp+zip', { stored: true }),
      xmlPart('Contents/section10.xml', sectionXml('셋째')),
      xmlPart('Contents/section2.xml', sectionXml('둘째')),
      xmlPart('Contents/section0.xml', sectionXml('첫째 &amp; 주석')),
      xmlPart('Contents/header.xml', '<h>머리</h>'),
    ]);
    expect(await readFiling(file('보고서.hwpx', hwpx))).toEqual({
      ok: true,
      text: '첫째 & 주석\n\n둘째\n\n셋째',
    });
  });

  it('is refused when it is no archive, or a part is cut short or not what it says', async () => {
    const unreadable = { ok: false, problem: 'unreadable' };
    expect(await readFiling(file('a.docx', 'not a zip'))).toEqual(unreadable);
    const whole = zip([xmlPart('word/document.xml', DOCUMENT_XML)]);
    expect(await readFiling(file('a.docx', whole.subarray(0, whole.length - 30)))).toEqual(
      unreadable,
    );
    // The local header cut away, the directory kept.
    expect(await readFiling(file('a.docx', whole.subarray(20)))).toEqual(unreadable);
    // A part that unpacks past what it says is stopped there.
    const short = zip([xmlPart('word/document.xml', DOCUMENT_XML, { said: 40 })]);
    expect(await readFiling(file('a.docx', short))).toEqual(unreadable);
    // Bytes that are no deflate stream.
    const garbage = Buffer.from(zip([xmlPart('word/document.xml', DOCUMENT_XML)]));
    garbage.fill(0xff, 40, 80);
    expect(await readFiling(file('a.docx', garbage))).toEqual(unreadable);
  });

  it('is refused before anything is unpacked when its parts say they unpack past the bound', async () => {
    const lying = zip([xmlPart('word/document.xml', DOCUMENT_XML, { said: 49 * 1024 * 1024 })]);
    expect(await readFiling(file('a.docx', lying))).toEqual({ ok: false, problem: 'too-large' });
    const sections = Array.from({ length: 3 }, (_, at) =>
      xmlPart(`Contents/section${String(at)}.xml`, sectionXml('x'), { said: 17 * 1024 * 1024 }),
    );
    expect(await readFiling(file('a.hwpx', zip(sections)))).toEqual({
      ok: false,
      problem: 'too-large',
    });
  });

  it('is refused when a part is encrypted', async () => {
    const archive = Buffer.from(zip([xmlPart('word/document.xml', DOCUMENT_XML)]));
    // The flags of the local header and of the directory's entry: bit 0, encrypted.
    archive.writeUInt16LE(archive.readUInt16LE(6) | 1, 6);
    const directory = archive.indexOf(Buffer.from([0x50, 0x4b, 0x01, 0x02]));
    archive.writeUInt16LE(archive.readUInt16LE(directory + 8) | 1, directory + 8);
    expect(await readFiling(file('a.docx', archive))).toEqual({ ok: false, problem: 'unreadable' });
  });
});

describe('the sections of a filing', () => {
  it("cuts DART's auditor's report at its headings and KAM, and its notes at their numbers", () => {
    const { sections, by } = segment(SAMPLES.dart.current.text);
    expect(by).toBe('filing');
    const notes = sections.filter((section) => section.kind === 'note');
    expect(notes.map((note) => note.number)).toEqual(['1', '2', '3', '13', '14', '15', '16', '17']);
    expect(notes.find((note) => note.number === '15')?.label).toBe('특수관계자 거래');
    const kam = sections.filter((section) => section.kind === 'kam');
    expect(kam.map((matter) => matter.label)).toEqual([
      '핵심감사사항(KAM)',
      '수익인식의 기간귀속',
      '재고자산의 순실현가능가치 평가',
    ]);
    expect(sections.map((section) => section.label)).toContain('계속기업 관련 중요한 불확실성');
  });

  it("cuts a 10-K at its items, its notes and the auditor's critical audit matters", () => {
    const { sections, by } = segment(SAMPLES.sec.current.text);
    expect(by).toBe('filing');
    expect(sections.filter((s) => s.kind === 'item').map((s) => s.number)).toEqual([
      '1',
      '1A',
      '7',
      '8',
    ]);
    expect(sections.filter((s) => s.kind === 'note').map((s) => s.number)).toEqual([
      '1',
      '10',
      '11',
      '12',
      '13',
    ]);
    const cams = sections.filter((s) => s.kind === 'cam').map((s) => s.label);
    expect(cams).toHaveLength(3);
    expect(cams[2]).toBe('Goodwill Impairment Assessment for the Energy Systems Reporting Unit');
    // The cover before the first heading is a section of its own, with no name.
    expect(sections[0]).toMatchObject({ kind: 'block', label: '' });
  });

  it('is the same whether the filing was text, a page of HTML or a Word document', async () => {
    for (const sample of [SAMPLES.dart.current, SAMPLES.sec.current]) {
      const lines = sample.text.split('\n');
      const escape = (text: string) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;');
      const row = (line: string) =>
        `<table><tr>${line
          .split('\t')
          .map((cell) => `<td>${escape(cell)}</td>`)
          .join('')}</tr></table>`;
      const html = lines
        .map((line) => (line.includes('\t') ? row(line) : `<p>${escape(line)}</p>`))
        .join('');
      const word = `<w:document xmlns:w="w"><w:body>${lines
        .map((line) => `<w:p><w:r><w:t xml:space="preserve">${escape(line)}</w:t></w:r></w:p>`)
        .join('')}</w:body></w:document>`;
      const names = (text: string) =>
        segment(text).sections.map(
          (section) => `${section.kind} ${section.number ?? ''} ${section.label}`,
        );
      const read = await readFiling(file('a.html', html));
      const docx = await readFiling(file('a.docx', zip([xmlPart('word/document.xml', word)])));
      if (!read.ok || !docx.ok) throw new Error('not read');
      expect(names(read.text)).toEqual(names(sample.text));
      expect(names(docx.text)).toEqual(names(sample.text));
    }
  });

  it('skips a table of contents that lists the headings again', () => {
    const text = [
      'Table of Contents',
      'Item 1. Business\t3',
      'Item 7. MD&A\t20',
      'Item 1. Business',
      'We make engines.',
      'Item 7. MD&A',
      'Revenue grew.',
    ].join('\n');
    const items = segment(text).sections.filter((section) => section.kind === 'item');
    expect(items.map((item) => item.body)).toEqual(['We make engines.', 'Revenue grew.']);
  });

  it('falls back to its own headings, and then to paragraphs', () => {
    const headed = segment(
      'Overview\nWe sell parts and service.\n\nOutlook\nWe expect growth next year.',
    );
    expect(headed.by).toBe('headings');
    expect(headed.sections.map((section) => section.label)).toEqual(['Overview', 'Outlook']);
    const plain = segment(
      'We sell parts and service to airlines around the world.\n\nWe expect growth in the coming year, as orders rose.',
    );
    expect(plain.by).toBe('paragraphs');
    expect(plain.sections).toHaveLength(2);
  });

  it(`cuts a filing into at most ${String(MAX_SECTIONS)} sections, the rest in the last`, () => {
    const text = Array.from(
      { length: MAX_SECTIONS + 50 },
      (_, at) =>
        // A title that ends in a number reads as a line of a table of contents, with its page.
        `Note ${String(at + 1)} — Other matters\nBody of note ${String(at + 1)}.`,
    ).join('\n');
    const { sections, capped } = segment(text);
    expect(capped).toBe(true);
    expect(sections).toHaveLength(MAX_SECTIONS);
    expect(sections.at(-1)?.body).toContain(`Body of note ${String(MAX_SECTIONS + 50)}.`);
  });
});

describe('what the first round of review found', () => {
  const notes = { notes: true, audit: undefined };

  it('takes a note or an item on a line of its own, and a title that ends in a number of its own', () => {
    expect(headingOf('Note 11', notes)).toEqual({ kind: 'note', number: '11', label: '' });
    expect(headingOf('주석 14', notes)).toEqual({ kind: 'note', number: '14', label: '' });
    expect(headingOf('Item 7', notes)).toEqual({ kind: 'item', number: '7', label: '' });
    expect(headingOf('Note 3 — ASC 606', notes)).toEqual({
      kind: 'note',
      number: '3',
      label: 'ASC 606',
    });
    expect(headingOf('Note 12 — IFRS 17', notes)).toMatchObject({ number: '12', label: 'IFRS 17' });
    expect(headingOf('주석 10. K-IFRS 1101', notes)).toMatchObject({ number: '10' });
    // A line of a table of contents still opens nothing: leaders, or a page after a tab or spaces.
    for (const line of [
      'Item 1A. Risk Factors\t15',
      'Item 7. Discussion ........ 45',
      'Note 11 — Contingencies   88',
      '주석 14. 특수관계자 거래 …… 31',
      'PART I\t3',
      'Part II ........ 25',
      'Item 7\t45',
    ]) {
      expect(headingOf(line, notes), line).toBeUndefined();
    }
    const cut = segment(
      'Note 11\nContingencies\nWe are sued for damages.\n\nNote 12\nDebt\nWe owe five million dollars.',
    );
    expect(cut.by).toBe('filing');
    expect(cut.sections.map((section) => [section.number, section.label, section.body])).toEqual([
      ['11', 'Contingencies', 'We are sued for damages.'],
      ['12', 'Debt', 'We owe five million dollars.'],
    ]);
  });

  it("reads past an attribute's value that holds an apostrophe without quotes", () => {
    expect(
      markupText(
        "<p title=Company's>Note 1. Revenue</p><p>Important disclosure about going concern.</p>",
      ),
    ).toBe('Note 1. Revenue\n\nImportant disclosure about going concern.');
    expect(
      markupText(`<p title="it's" data-x = 'say "hi"'>kept</p><img alt=McDonald's>after`),
    ).toBe('kept\nafter');
    expect(markupText("<p title=a='b>Note 1. Revenue</p><p>kept</p>")).toBe(
      'Note 1. Revenue\n\nkept',
    );
  });

  it('refuses a package that holds a part twice under one name', async () => {
    const mimetype = xmlPart('mimetype', 'application/hwp+zip', { stored: true });
    const hwpx = zip([
      mimetype,
      xmlPart('Contents/section0.xml', sectionXml('First Section')),
      xmlPart('Contents/section0.xml', sectionXml('Second Section')),
    ]);
    expect(await readFiling(file('a.hwpx', hwpx))).toEqual({ ok: false, problem: 'unreadable' });
    const cased = zip([
      mimetype,
      xmlPart('Contents/section0.xml', sectionXml('First Section')),
      xmlPart('Contents/Section0.xml', sectionXml('Second Section')),
    ]);
    expect(await readFiling(file('a.hwpx', cased))).toEqual({ ok: false, problem: 'unreadable' });
    const docx = zip([
      xmlPart('word/document.xml', DOCUMENT_XML),
      xmlPart('word/document.xml', '<w:document><w:t>smuggled</w:t></w:document>'),
    ]);
    expect(await readFiling(file('a.docx', docx))).toEqual({ ok: false, problem: 'unreadable' });
  });

  it(`refuses a package of more than ${String(MAX_PACKAGE_PARTS)} sections, never reading only the first`, async () => {
    const mimetype = xmlPart('mimetype', 'application/hwp+zip', { stored: true });
    const sections = (count: number) =>
      Array.from({ length: count }, (_, at) =>
        xmlPart(`Contents/section${String(at)}.xml`, sectionXml(`Section ${String(at)} text`)),
      );
    const most = await readFiling(file('a.hwpx', zip([mimetype, ...sections(MAX_PACKAGE_PARTS)])));
    if (!most.ok) throw new Error(most.problem);
    expect(most.text).toContain(`Section ${String(MAX_PACKAGE_PARTS - 1)} text`);
    expect(
      await readFiling(file('a.hwpx', zip([mimetype, ...sections(MAX_PACKAGE_PARTS + 1)]))),
    ).toEqual({ ok: false, problem: 'too-large' });
  });

  it("reads a package's part written in UTF-16, as a file of its own is", async () => {
    const xml =
      '<w:document><w:body><w:p><w:r><w:t>한글 주석</w:t></w:r></w:p></w:body></w:document>';
    const utf16 = Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(xml, 'utf16le')]);
    const docx = zip([{ name: 'word/document.xml', data: utf16 }]);
    expect(await readFiling(file('a.docx', docx))).toEqual({ ok: true, text: '한글 주석' });
  });

  it("reads a character reference's name only among the names it knows, never an object's own", () => {
    expect(referenced('amp')).toBe('&');
    expect(referenced('MDASH')).toBe('—');
    for (const name of ['constructor', '__proto__', 'hasownproperty', 'tostring', 'valueof']) {
      expect(referenced(name), name).toBeUndefined();
    }
  });
});

describe('what the second round of review found', () => {
  it("keeps a heading's title written on the next line in its title", () => {
    const cut = segment(
      'Note 11\nContingencies\nWe are sued for damages.\n\n주석 12\n특수관계자 거래\n매출 100억원.\n\nNote 13 — Debt\nWe owe five million dollars.',
    );
    expect(cut.sections.map((section) => [section.title, section.label])).toEqual([
      ['Note 11 — Contingencies', 'Contingencies'],
      ['주석 12 — 특수관계자 거래', '특수관계자 거래'],
      ['Note 13 — Debt', 'Debt'],
    ]);
  });
});
