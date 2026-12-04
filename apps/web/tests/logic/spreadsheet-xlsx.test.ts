/**
 * The in-memory backend's workbook reader held to the server's
 * (`crates/server/src/file_text/xlsx_structured`): what it refuses and why, the
 * sheets it lists and falls back on, and the section of a number format that
 * shows a value.
 */
import { describe, expect, it } from 'vitest';

import { readGrid, SPREADSHEET_BOUNDS } from '$lib/state/memory/spreadsheet-read.ts';
import { readWorkbook, WorkbookRefusal } from '$lib/state/memory/spreadsheet-xlsx.ts';

import { zip } from '../support/viewer-files.ts';
import { cell, workbook } from '../support/viewer-xlsx.ts';

const R = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const inline = (reference: string, text: string): string =>
  cell(reference, 0, 'inlineStr', 0, `<is><t>${text}</t></is>`);

/** A workbook of one sheet whose parts are all stored, or all deflated. */
function plainWorkbook(stored: boolean): Buffer {
  const part = (name: string, xml: string) => ({ name, data: Buffer.from(xml, 'utf8'), stored });
  return zip([
    part(
      'xl/workbook.xml',
      `<workbook xmlns:r="${R}"><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>`,
    ),
    part(
      'xl/_rels/workbook.xml.rels',
      `<Relationships><Relationship Id="rId1" Type="${R}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>`,
    ),
    part(
      'xl/worksheets/sheet1.xml',
      `<worksheet><sheetData><row r="1">${inline('A1', 'Title')}</row><row r="2">${inline('A2', 'Task')}</row></sheetData></worksheet>`,
    ),
  ]);
}

async function refusalOf(read: Promise<unknown>): Promise<string> {
  try {
    await read;
  } catch (error) {
    if (error instanceof WorkbookRefusal) return error.why;
    throw error;
  }
  return 'read';
}

describe('readWorkbook', () => {
  it('tells a part past the budget from a stream that is no DEFLATE', async () => {
    const small = { ...SPREADSHEET_BOUNDS, unpacked: 64 };
    expect(await refusalOf(readWorkbook(plainWorkbook(true), undefined, small))).toBe('unpacked');
    expect(await refusalOf(readWorkbook(plainWorkbook(false), undefined, small))).toBe('unpacked');
    const broken = Uint8Array.from(plainWorkbook(false));
    // The first part's data starts after its 30-byte header and its name: 0xFF is a
    // block of the type DEFLATE reserves.
    broken[30 + 'xl/workbook.xml'.length] = 0xff;
    expect(await refusalOf(readWorkbook(broken, undefined, SPREADSHEET_BOUNDS))).toBe('unreadable');
    const read = await readWorkbook(plainWorkbook(true), undefined, SPREADSHEET_BOUNDS);
    expect(read.rows.map((row) => row.cells)).toEqual([['Title'], ['Task']]);
  });

  it('bounds the text of a sheet together', async () => {
    const tight = { ...SPREADSHEET_BOUNDS, textBytes: 8 };
    expect(await refusalOf(readWorkbook(plainWorkbook(false), undefined, tight))).toBe('tooLarge');
  });
});

describe('readGrid of a workbook', () => {
  it('refuses a shared string that is not there, and a ZIP that is no workbook', async () => {
    const missing = workbook({
      sheets: [{ name: 'S', xml: `<sheetData><row r="1">${cell('A1', 1, 's')}</row></sheetData>` }],
      strings: ['only'],
    });
    await expect(readGrid('m.xlsx', new Uint8Array(missing), undefined)).rejects.toMatchObject({
      status: 422,
      reason: 'spreadsheet_unreadable',
    });
    const document = zip([{ name: 'word/document.xml', data: Buffer.from('<document/>') }]);
    await expect(readGrid('d.xlsx', new Uint8Array(document), undefined)).rejects.toMatchObject({
      status: 422,
      reason: 'spreadsheet_unsupported',
    });
    // Its package names its main part, which is no workbook.
    const rels = `<Relationships><Relationship Id="rId1" Type="${R}/officeDocument" Target="word/document.xml"/></Relationships>`;
    const docx = zip([
      { name: '_rels/.rels', data: Buffer.from(rels) },
      { name: 'word/document.xml', data: Buffer.from('<w:document><w:body/></w:document>') },
    ]);
    await expect(readGrid('x.xlsx', new Uint8Array(docx), undefined)).rejects.toMatchObject({
      status: 422,
      reason: 'spreadsheet_unsupported',
    });
  });

  it('lists worksheets alone, and falls back on a hidden first sheet', async () => {
    const charted = workbook({
      sheets: [
        { name: 'Chart', xml: '', chart: true },
        { name: 'Tasks', xml: `<sheetData><row r="1">${inline('A1', 'Title')}</row></sheetData>` },
      ],
    });
    const grid = await readGrid('c.xlsx', new Uint8Array(charted), undefined);
    expect([grid.sheets, grid.selectedSheet]).toEqual([['Tasks'], 'Tasks']);

    const hidden = workbook({
      sheets: [
        {
          name: 'Data',
          state: 'hidden',
          xml: `<sheetData><row r="1">${inline('A1', 'Title')}</row><row r="2">${inline('A2', 'kept')}</row></sheetData>`,
        },
        { name: 'Blank', xml: '<sheetData/>' },
      ],
    });
    const fallback = await readGrid('h.xlsx', new Uint8Array(hidden), undefined);
    expect([fallback.selectedSheet, fallback.rows.map((row) => row.cells)]).toEqual([
      'Data',
      [['kept']],
    ]);
  });

  it('passes over a first sheet of nothing but control characters, as the server does', async () => {
    const belled = workbook({
      sheets: [
        {
          name: 'Bell',
          xml: `<sheetData><row r="1">${inline('A1', '_x0007_ _xFEFF_')}</row></sheetData>`,
        },
        { name: 'Data', xml: `<sheetData><row r="1">${inline('A1', 'Title')}</row></sheetData>` },
      ],
    });
    const grid = await readGrid('b.xlsx', new Uint8Array(belled), undefined);
    expect(grid.selectedSheet).toBe('Data');
    const asked = await readGrid('b.xlsx', new Uint8Array(belled), 'Bell').catch(
      (error: unknown) => error,
    );
    expect(asked).toMatchObject({ status: 422, reason: 'spreadsheet_empty' });
  });

  it('passes over a sheet past a bound of its own for the next that fits', async () => {
    const wide = `<sheetData><row r="1">${inline('BM1', 'x')}</row></sheetData>`;
    const file = workbook({
      sheets: [
        { name: 'Raw', xml: wide },
        { name: 'Summary', xml: `<sheetData><row r="1">${inline('A1', 'Sum')}</row></sheetData>` },
      ],
    });
    const grid = await readGrid('p.xlsx', new Uint8Array(file), undefined);
    expect([grid.sheets, grid.selectedSheet]).toEqual([['Raw', 'Summary'], 'Summary']);
    expect(grid.warnings.map((warning) => warning.code)).toEqual(['other']);
    await expect(readGrid('p.xlsx', new Uint8Array(file), 'Raw')).rejects.toMatchObject({
      reason: 'spreadsheet_too_large',
    });
    const alone = workbook({ sheets: [{ name: 'Raw', xml: wide }] });
    await expect(readGrid('a.xlsx', new Uint8Array(alone), undefined)).rejects.toMatchObject({
      reason: 'spreadsheet_too_large',
    });
  });

  it('shows numbers to fifteen significant digits, as the server does', async () => {
    // As the server shows them (`xlsx_structured/tests.rs`): a tie rounds up, a whole
    // number of 16 digits is kept.
    const values = [
      '0.30000000000000004',
      '45000',
      '1.5',
      '1.2345678901234567E+25',
      '-2.0000000000000004',
      '10000000000000.25',
      '-10000000000000.25',
      '1234567890123456',
      '1.0000000000000001E-7',
    ];
    const cells = values
      .map((value, at) => cell(`${String.fromCharCode(65 + at)}2`, value))
      .join('');
    const file = workbook({
      sheets: [
        {
          name: 'S',
          xml: `<sheetData><row r="1">${inline('A1', 'N')}</row><row r="2">${cells}</row></sheetData>`,
        },
      ],
    });
    const grid = await readGrid('n.xlsx', new Uint8Array(file), undefined);
    expect(grid.rows.map((row) => row.cells)).toEqual([
      [
        '0.3',
        '45000',
        '1.5',
        '1.2345678901234567E+25',
        '-2',
        '10000000000000.3',
        '-10000000000000.3',
        '1234567890123456',
        '1.0000000000000001E-7',
      ],
    ]);
  });

  it('shows a number by the section of its format that takes it', async () => {
    const styles =
      '<numFmts count="2"><numFmt numFmtId="164" formatCode="0.00;[Red]-0.00;h:mm"/><numFmt numFmtId="165" formatCode="[&lt;1]h:mm;0.00"/></numFmts><cellXfs count="3"><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="165"/></cellXfs>';
    const rows = [
      `<row r="1">${inline('A1', 'A')}${inline('B1', 'B')}${inline('C1', 'C')}${inline('D1', 'D')}</row>`,
      `<row r="2">${cell('A2', 1.5, undefined, 1)}${cell('B2', 0, undefined, 1)}${cell('C2', 0.5, undefined, 2)}${cell('D2', 3, undefined, 2)}</row>`,
    ].join('');
    const file = workbook({
      sheets: [{ name: 'S', xml: `<sheetData>${rows}</sheetData>` }],
      stylesXml: styles,
    });
    const grid = await readGrid('f.xlsx', new Uint8Array(file), undefined);
    expect(grid.rows.map((row) => row.cells)).toEqual([['1.5', '00:00', '12:00', '3']]);
  });
});
