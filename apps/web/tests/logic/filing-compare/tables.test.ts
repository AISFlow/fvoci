/**
 * How a table in a file is read into lines of cells: one line to a row,
 * whether the file is minified or pretty-printed, its head and body no
 * paragraphs, and a cell spanning columns given a tab for each (HTML's
 * `colspan`, Word's `gridSpan`, Hangul's `colSpan`).
 */
import { describe, expect, it } from 'vitest';

import { markupText } from '../../../src/lib/features/filing-compare/parse/markup.ts';
import {
  readFiling,
  type ChosenFile,
} from '../../../src/lib/features/filing-compare/parse/read.ts';
import { zip, type ZipMember } from '../../support/viewer-files.ts';

/** A file of `bytes` named `name`. */
function file(name: string, bytes: Uint8Array): ChosenFile {
  return {
    name,
    size: bytes.byteLength,
    arrayBuffer: () => Promise.resolve(Uint8Array.from(bytes).buffer),
  };
}

const xmlPart = (name: string, xml: string, extra: Partial<ZipMember> = {}): ZipMember => ({
  name,
  data: Buffer.from(xml, 'utf8'),
  ...extra,
});

describe('a table read from a file', () => {
  const rows = '과목\t주석\t당기\t전기\n현금\t5\t1,200\t900';

  it('parts the rows of a table by one line, minified or pretty-printed, its head and body no paragraphs', () => {
    expect(
      markupText(
        '<table><thead><tr><th>과목</th><th>주석</th><th>당기</th><th>전기</th></tr></thead><tbody><tr><td>현금</td><td>5</td><td>1,200</td><td>900</td></tr></tbody><tfoot><tr><td>합계</td><td></td><td>1,200</td><td>900</td></tr></tfoot></table>',
      ),
    ).toBe(`${rows}\n합계\t\t1,200\t900`);
    const pretty = [
      '<p>Cash</p>',
      '<table>',
      '  <thead>',
      '    <tr>',
      ...['과목', '주석', '당기', '전기'].map((cell) => `      <th>${cell}</th>`),
      '    </tr>',
      '  </thead>',
      '  <tbody>',
      '    <tr>',
      ...['현금', '5', '1,200', '900'].map((cell) => `      <td>\n        ${cell}\n      </td>`),
      '    </tr>',
      '  </tbody>',
      '</table>',
      '<p>After</p>',
    ].join('\n');
    expect(markupText(pretty)).toBe(`Cash\n\n${rows}\n\nAfter`);
  });

  it('parts the rows of a pretty-printed Word or Hangul table by one line', async () => {
    const cellsOf = (cells: readonly string[], cell: (text: string) => string) =>
      cells.map((text) => `      ${cell(text)}`).join('\n');
    const word = (text: string) =>
      `<w:tc>\n        <w:p><w:r><w:t>${text}</w:t></w:r></w:p>\n      </w:tc>`;
    const docx = [
      '<?xml version="1.0"?><w:document xmlns:w="w"><w:body>',
      '  <w:tbl>',
      '    <w:tblPr><w:tblW w:w="0"/></w:tblPr>',
      '    <w:tr>',
      cellsOf(['과목', '주석', '당기', '전기'], word),
      '    </w:tr>',
      '    <w:tr>',
      cellsOf(['현금', '5', '1,200', '900'], word),
      '    </w:tr>',
      '  </w:tbl>',
      '</w:body></w:document>',
    ].join('\n');
    const read = await readFiling(file('a.docx', zip([xmlPart('word/document.xml', docx)])));
    expect(read).toEqual({ ok: true, text: rows });
    const hangul = (text: string) =>
      `<hp:tc>\n        <hp:subList><hp:p><hp:run><hp:t>${text}</hp:t></hp:run></hp:p></hp:subList>\n        <hp:cellSpan colSpan="1" rowSpan="1"/>\n      </hp:tc>`;
    const section = [
      '<?xml version="1.0"?><hs:sec xmlns:hs="s" xmlns:hp="p">',
      '  <hp:p><hp:run><hp:tbl>',
      '    <hp:tr>',
      cellsOf(['과목', '주석', '당기', '전기'], hangul),
      '    </hp:tr>',
      '    <hp:tr>',
      cellsOf(['현금', '5', '1,200', '900'], hangul),
      '    </hp:tr>',
      '  </hp:tbl></hp:run></hp:p>',
      '</hs:sec>',
    ].join('\n');
    const hwpx = zip([
      xmlPart('mimetype', 'application/hwp+zip', { stored: true }),
      xmlPart('Contents/section0.xml', section),
    ]);
    expect(await readFiling(file('a.hwpx', hwpx))).toEqual({ ok: true, text: rows });
  });

  it('leaves a column spanned from a row above empty, within the head or body it is in', () => {
    expect(
      markupText(
        '<table><tr><th rowspan="2">과목</th><th>제57기말</th><th>제56기말</th></tr><tr><th>2026</th><th>2025</th></tr>' +
          '<tr><td rowspan="2">자산</td><td>100</td><td>90</td></tr><tr><td>50</td><td>40</td></tr></table>',
      ),
    ).toBe('과목\t제57기말\t제56기말\n\t2026\t2025\n자산\t100\t90\n\t50\t40');
    // A head's cell spans no row of the body.
    expect(
      markupText(
        '<table><thead><tr><th rowspan="2">구분</th><th>당기</th></tr></thead><tbody><tr><td>현금</td><td>100</td></tr></tbody></table>',
      ),
    ).toBe('구분\t당기\n현금\t100');
  });

  it('gives a cell spanning columns a tab for each, at most 32', async () => {
    expect(
      markupText(
        '<table><tr><th>Segment</th><th colspan="2">FY 2026</th><th colspan=\'2\'>FY 2025</th></tr><tr><td>Cloud</td><td>$</td><td>100</td><td>$</td><td>90</td></tr></table>',
      ),
    ).toBe('Segment\tFY 2026\t\tFY 2025\nCloud\t$\t100\t$\t90');
    expect(markupText('<table><tr><td colspan="999">a</td><td>b</td></tr></table>')).toBe(
      `a${'\t'.repeat(32)}b`,
    );
    for (const span of ['0', '-2', 'x', '']) {
      expect(
        markupText(`<table><tr><td colspan="${span}">a</td><td>b</td></tr></table>`),
        span,
      ).toBe('a\tb');
    }
    // Left open, as HTML allows: the next cell ends it with its span.
    expect(markupText('<table><tr><td colspan=3>a<td>b</table>')).toBe('a\t\t\tb');
    const docx = zip([
      xmlPart(
        'word/document.xml',
        '<w:document xmlns:w="w"><w:body><w:tbl><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>FY 2026</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>FY 2025</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>',
      ),
    ]);
    expect(await readFiling(file('a.docx', docx))).toEqual({
      ok: true,
      text: 'FY 2026\t\tFY 2025',
    });
    const hwpx = zip([
      xmlPart('mimetype', 'application/hwp+zip', { stored: true }),
      xmlPart(
        'Contents/section0.xml',
        '<hs:sec xmlns:hs="s" xmlns:hp="p"><hp:p><hp:run><hp:tbl><hp:tr><hp:tc><hp:subList><hp:p><hp:run><hp:t>FY 2026</hp:t></hp:run></hp:p></hp:subList><hp:cellSpan colSpan="2" rowSpan="1"/></hp:tc><hp:tc><hp:subList><hp:p><hp:run><hp:t>FY 2025</hp:t></hp:run></hp:p></hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p></hs:sec>',
      ),
    ]);
    expect(await readFiling(file('a.hwpx', hwpx))).toEqual({
      ok: true,
      text: 'FY 2026\t\tFY 2025',
    });
  });
});
