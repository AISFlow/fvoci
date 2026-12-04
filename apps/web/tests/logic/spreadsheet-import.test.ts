/**
 * Spreadsheets as the memory backend reads them: the shared vectors of the
 * cells and the columns (`contracts/spreadsheet-vectors.json`), which the
 * server's model is held to as well, and the grid of a CSV in UTF-8 or
 * CP949, a TSV and a workbook, with the server's bounds and refusals.
 */
import { readFileSync } from 'node:fs';
import path from 'node:path';

import { describe, expect, it } from 'vitest';

import {
  chooseTitleColumn,
  inferColumn,
  isEmailAddress,
  isWebUrl,
  parseCheckbox,
  parseDay,
  parseNumber,
  splitChoices,
} from '$lib/state/memory/spreadsheet-cells.ts';
import { layoutOf, planCards, previewOf } from '$lib/state/memory/spreadsheet-plan.ts';
import { readGrid } from '$lib/state/memory/spreadsheet-read.ts';

import { cell, serial1900, workbook } from '../support/viewer-xlsx.ts';

interface Vectors {
  checkbox: [string, boolean | null][];
  number: [string, string | null][];
  day: [string, string | null][];
  url: [string, boolean][];
  email: [string, boolean][];
  choices: [string, string[]][];
  columns: { header: string; values: string[]; type: string; options: string[] }[];
  titles: { headers: string[]; columns: string[][]; title: number }[];
}

const vectors = JSON.parse(
  readFileSync(
    path.resolve(import.meta.dirname, '../../../../contracts/spreadsheet-vectors.json'),
    'utf8',
  ),
) as Vectors;

const bytes = (text: string): Uint8Array => new TextEncoder().encode(text);
const hex = (digits: string): Uint8Array =>
  Uint8Array.from(digits.match(/../g) ?? [], (pair) => parseInt(pair, 16));

describe('the shared vectors', () => {
  it('reads cells as the server does', () => {
    for (const [text, want] of vectors.checkbox)
      expect(parseCheckbox(text) ?? null, text).toBe(want);
    for (const [text, want] of vectors.number) expect(parseNumber(text) ?? null, text).toBe(want);
    for (const [text, want] of vectors.day) expect(parseDay(text) ?? null, text).toBe(want);
    for (const [text, want] of vectors.url) expect(isWebUrl(text), text).toBe(want);
    for (const [text, want] of vectors.email) expect(isEmailAddress(text), text).toBe(want);
    for (const [text, want] of vectors.choices) expect(splitChoices(text), text).toEqual(want);
  });

  it('infers columns and chooses the title as the server does', () => {
    for (const column of vectors.columns) {
      const kind = inferColumn(column.header, column.values);
      expect({ type: kind.propertyType, options: kind.options }, column.header).toEqual({
        type: column.type,
        options: column.options,
      });
    }
    for (const case_ of vectors.titles) {
      expect(chooseTitleColumn(case_.headers, case_.columns), case_.headers.join()).toBe(
        case_.title,
      );
    }
  });
});

describe('readGrid', () => {
  it('reads UTF-8 with its mark, numbers rows past blank lines, and infers the columns', async () => {
    const text = '\uFEFF제목,상태,점수\r\n첫 카드,할 일,"1,200"\r\n\r\n"둘째\r\n줄",진행 중,3\r\n';
    const grid = await readGrid('업무.csv', bytes(text), undefined);
    expect(grid.format).toBe('csv');
    expect(grid.encoding).toBe('utf8');
    expect(grid.sheets).toEqual(['업무']);
    expect(grid.rows.map((row) => row.number)).toEqual([2, 4]);
    expect(grid.rows[1]?.cells[0]).toBe('둘째\n줄');
    expect(grid.skippedEmptyRows).toBe(1);
    const preview = previewOf(grid, '업무.csv');
    expect(preview.inferredColumns.map((column) => [column.target, column.propertyType])).toEqual([
      ['title', 'text'],
      ['newProperty', 'select'],
      ['newProperty', 'number'],
    ]);
  });

  it('keeps 64 fields of a row: one past them refuses, a blank one is let go', async () => {
    const commas = ','.repeat(1 << 20);
    await expect(
      readGrid('w.csv', bytes(`Title\nTask${commas}x\n`), undefined),
    ).rejects.toMatchObject({
      reason: 'spreadsheet_too_large',
      message: 'row 2 has more than 64 columns',
    });
    const blank = await readGrid(
      'b.csv',
      bytes(`Title\nTask${commas}\n${commas}\nNext\n`),
      undefined,
    );
    expect(blank.rows.map((row) => [row.number, row.cells])).toEqual([
      [2, ['Task']],
      [4, ['Next']],
    ]);
    const quoted = await readGrid(
      'q.csv',
      bytes('Title,Note\r\n"a""b"c,"x,y"\rq"r,""\n"open\nend'),
      undefined,
    );
    expect(quoted.rows.map((row) => [row.number, row.cells])).toEqual([
      [2, ['a"bc', 'x,y']],
      [3, ['q"r']],
      [4, ['open\nend']],
    ]);
  });

  it('reads CP949 text, a TSV by its name, and semicolons by their count', async () => {
    const korean = await readGrid(
      '명단.csv',
      hex('c0ccb8a72cb8deb8f00ac8abb1e6b5bf2cbec8b3e7c7cfbcbcbfe40a'),
      undefined,
    );
    expect(korean.encoding).toBe('euc-kr');
    expect(korean.headers).toEqual(['이름', '메모']);
    expect(korean.rows[0]?.cells).toEqual(['홍길동', '안녕하세요']);
    const tsv = await readGrid('a.tsv', bytes('A\tB\n1,5\t2\n'), undefined);
    expect([tsv.format, tsv.rows[0]?.cells]).toEqual(['tsv', ['1,5', '2']]);
    const semicolons = await readGrid('a.csv', bytes('A;B\n1;2\n'), undefined);
    expect(semicolons.rows[0]?.cells).toEqual(['1', '2']);
  });

  it('passes a blank line first for the delimiter, drops a row cleaning empties, and bounds a cell in NFC', async () => {
    const text = (value: string) => new TextEncoder().encode(value);
    const lead = await readGrid('lead.csv', text('\r\n  \r\nTitle;Note\r\nA;B\r\n'), undefined);
    expect(lead.headers).toEqual(['Title', 'Note']);
    expect(lead.rows).toEqual([{ number: 4, cells: ['A', 'B'] }]);
    const bell = await readGrid('bell.csv', text('\u0007\nTitle\nTask\n'), undefined);
    expect(bell.headers).toEqual(['Title']);
    expect(bell.rows.map((row) => row.number)).toEqual([3]);
    expect(bell.warnings.map((warning) => warning.code)).toContain('controlCharacters');
    // U+0344 is two bytes, and NFC makes it U+0308 U+0301: four.
    const long = `Title\n${'\u0344'.repeat(20_000)}\n`;
    await expect(readGrid('nfc.csv', text(long), undefined)).rejects.toMatchObject({
      status: 422,
      reason: 'spreadsheet_too_large',
    });
  });

  it('skips a column with nothing in any row, past the rows sampled too', async () => {
    const unused = await readGrid('u.csv', bytes('Task,Unused\nWrite,\nRead,\n'), undefined);
    expect(previewOf(unused, 'u.csv').inferredColumns.map((column) => column.target)).toEqual([
      'title',
      'skip',
    ]);
    const rows = Array.from({ length: 201 }, (_, row) => `t${row},`).join('\n');
    const late = await readGrid('l.csv', bytes(`Task,Late\n${rows}\nlast,here\n`), undefined);
    expect(previewOf(late, 'l.csv').inferredColumns[1]?.target).toBe('newProperty');
  });

  it('names headers that are missing or repeated', async () => {
    const grid = await readGrid('h.csv', bytes('Name,,name\na,b,c\n'), undefined);
    expect(grid.headers).toEqual(['Name', 'B', 'name (2)']);
    expect(grid.warnings.map((warning) => warning.code)).toEqual([
      'headerRenamed',
      'headerRenamed',
    ]);
  });

  it('reads the first sheet with cells of a workbook, its days, strings and booleans', async () => {
    const styles =
      '<numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy-mm-dd hh:mm"/></numFmts><cellXfs count="3"><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/></cellXfs>';
    const rows = [
      `<row r="1">${cell('A1', 0, 's')}${cell('B1', 1, 's')}${cell('C1', 0, 'inlineStr', 0, '<is><t>Done</t></is>')}</row>`,
      `<row r="2">${cell('A2', 2, 's')}${cell('B2', serial1900(2026, 3, 5), undefined, 1)}${cell('C2', 1, 'b')}</row>`,
      `<row r="3">${cell('A3', 0, 'inlineStr', 0, '<is><t>Two</t></is>')}${cell('B3', serial1900(2026, 3, 6, 9, 30), undefined, 2)}${cell('C3', 0, 'b')}</row>`,
    ].join('');
    const file = workbook({
      sheets: [
        { name: 'Empty', xml: '<sheetData/>' },
        { name: 'Tasks', xml: `<sheetData>${rows}</sheetData>` },
      ],
      strings: ['Task', 'Due', 'One'],
      stylesXml: styles,
    });
    const grid = await readGrid('plan.xlsx', new Uint8Array(file), undefined);
    expect([grid.format, grid.sheets, grid.selectedSheet]).toEqual([
      'xlsx',
      ['Empty', 'Tasks'],
      'Tasks',
    ]);
    expect(grid.headers).toEqual(['Task', 'Due', 'Done']);
    expect(grid.rows.map((row) => row.cells)).toEqual([
      ['One', '2026-03-05', 'TRUE'],
      ['Two', '2026-03-06 09:30', 'FALSE'],
    ]);
    await expect(readGrid('plan.xlsx', new Uint8Array(file), 'Gone')).rejects.toMatchObject({
      status: 422,
      reason: 'spreadsheet_sheet_missing',
    });
    await expect(readGrid('plan.xlsx', new Uint8Array(file), 'Empty')).rejects.toMatchObject({
      reason: 'spreadsheet_empty',
    });
  });

  it('keeps the days of a span of time, and undoes the escapes of strings, as the server does', async () => {
    const styles =
      '<numFmts count="2"><numFmt numFmtId="164" formatCode="[h]:mm"/><numFmt numFmtId="165" formatCode="[mm]:ss"/></numFmts><cellXfs count="5"><xf numFmtId="0"/><xf numFmtId="46"/><xf numFmtId="164"/><xf numFmtId="165"/><xf numFmtId="20"/></cellXfs>';
    const rows = [
      `<row r="1">${cell('A1', 0, 's')}${cell('B1', 0, 'inlineStr', 0, '<is><t>Spent</t></is>')}${cell('C1', 0, 'inlineStr', 0, '<is><t>Pace</t></is>')}${cell('D1', 0, 'inlineStr', 0, '<is><t>At</t></is>')}</row>`,
      `<row r="2">${cell('A2', 1, 's')}${cell('B2', 1.5, undefined, 1)}${cell('C2', 0.0625, undefined, 3)}${cell('D2', 1.5, undefined, 4)}</row>`,
      `<row r="3">${cell('A3', 0, 'inlineStr', 0, '<is><t>_xD800_ _x41_</t></is>')}${cell('B3', 2.25, undefined, 2)}${cell('C3', 'one_x0020_two', 'str', 0, '<f>A1</f><v>one_x0020_two</v>')}</row>`,
    ].join('');
    const file = workbook({
      sheets: [{ name: 'Log', xml: `<sheetData>${rows}</sheetData>` }],
      strings: ['Task_x0021_', 'x_x005F_x0041_y'],
      stylesXml: styles,
    });
    const grid = await readGrid('log.xlsx', new Uint8Array(file), undefined);
    expect(grid.headers).toEqual(['Task!', 'Spent', 'Pace', 'At']);
    expect(grid.rows.map((row) => row.cells)).toEqual([
      // 1.5 days as `[h]:mm:ss` is 36 hours; as `h:mm` it is noon.
      ['x_x0041_y', '36:00', '01:30', '12:00'],
      ['_xD800_ _x41_', '54:00', 'one two'],
    ]);
  });

  it('refuses what is past a bound or no spreadsheet as the server does', async () => {
    const tall = ['Title', ...Array.from({ length: 5_001 }, (_, row) => `row ${row}`)].join('\n');
    const wide = Array.from({ length: 65 }, (_, column) => `c${column}`).join(',');
    for (const [name, content, reason] of [
      ['tall.csv', bytes(tall), 'spreadsheet_too_large'],
      ['wide.csv', bytes(wide), 'spreadsheet_too_large'],
      ['scan.pdf', bytes('%PDF-1.7'), 'spreadsheet_unsupported'],
      ['odd.csv', new Uint8Array([0xff, 0xff, 0x0a]), 'spreadsheet_unreadable'],
      ['fake.xlsx', bytes('not a zip'), 'spreadsheet_unreadable'],
      ['blank.csv', bytes('\n \n'), 'spreadsheet_empty'],
    ] as const) {
      await expect(readGrid(name, content, undefined), name).rejects.toMatchObject({
        status: 422,
        reason,
      });
    }
    await expect(
      readGrid('huge.csv', new Uint8Array(16 * 1024 * 1024 + 1), undefined),
    ).rejects.toMatchObject({ status: 413, reason: 'file_too_large' });
  });
});

describe('planCards', () => {
  it('maps columns, adds options without repeating them, and drops what does not fit', async () => {
    const grid = await readGrid(
      'p.csv',
      bytes('Task,Stage,Points\nA,todo,1\nB,Blocked,x\n,,\n'),
      undefined,
    );
    const existing = [
      {
        id: 'stage',
        name: 'Stage',
        type: 'select' as const,
        options: [{ id: 't', label: 'Todo', color: 'gray' as const }],
      },
    ];
    const layout = layoutOf(
      grid,
      [
        { column: 0, target: 'title' },
        { column: 1, target: 'property', propertyId: 'stage' },
        { column: 2, target: 'newProperty', propertyType: 'number' },
      ],
      existing,
    );
    let next = 0;
    const plan = planCards(grid, layout, existing, () => `id${++next}`, true);
    expect(plan.cardProperties[0]?.options.map((option) => option.label)).toEqual([
      'Todo',
      'Blocked',
    ]);
    expect(plan.addedPropertyIds).toHaveLength(1);
    expect(plan.cards.map((card) => card.title)).toEqual(['A', 'B']);
    expect(plan.cards[0]?.properties).toEqual({ stage: 't', id1: '1' });
    const bodied = await readGrid('b.csv', bytes('Task,Notes\nA,**중요** 일\n'), undefined);
    const bodyLayout = layoutOf(
      bodied,
      [
        { column: 0, target: 'title' },
        { column: 1, target: 'body' },
      ],
      undefined,
    );
    // The body is Markdown, as the server reads it.
    expect(planCards(bodied, bodyLayout, [], () => 'b', true).cards[0]?.body).toEqual({
      type: 'doc',
      content: [
        {
          type: 'paragraph',
          content: [
            { type: 'text', text: '중요', marks: [{ type: 'bold' }] },
            { type: 'text', text: ' 일' },
          ],
        },
      ],
    });
    expect(plan.cards[1]?.properties.id1).toBeUndefined();
    expect(plan.warnings.map((warning) => warning.code)).toEqual(['valueDropped']);
    expect(plan.skippedEmptyRows).toBe(0);
    expect(() =>
      layoutOf(
        grid,
        [
          { column: 0, target: 'title' },
          { column: 1, target: 'title' },
        ],
        existing,
      ),
    ).toThrow(expect.objectContaining({ status: 400 }) as Error);
  });

  it('keeps 20 choices a cell and cuts labels to 200 as the server does, and says so', async () => {
    const many = Array.from({ length: 22 }, (_, at) => `c${at + 1}`).join(';');
    const longA = `${'A'.repeat(199)} B`;
    const [sameX, sameY] = [`${'Q'.repeat(200)}X`, `${'Q'.repeat(200)}Y`];
    const csv = `Title\tTags\tKind\nmany\t${many}\t${longA}\nx\tc1\t${sameX}\ny\tc2\t${sameY}\n`;
    const grid = await readGrid('c.tsv', bytes(csv), undefined);
    const layout = layoutOf(
      grid,
      [
        { column: 0, target: 'title' },
        { column: 1, target: 'newProperty', propertyType: 'multiSelect' },
        { column: 2, target: 'newProperty', propertyType: 'select' },
      ],
      undefined,
    );
    let next = 0;
    const plan = planCards(grid, layout, [], () => `id${++next}`, true);
    const [tags, kind] = plan.cardProperties;
    const first = plan.cards[0]?.properties ?? {};
    expect(first[tags?.id ?? '']).toHaveLength(20);
    // The label cut at 200 ends in a space: the option and the value meet all the same.
    expect(kind?.options[0]?.label).toBe('A'.repeat(199));
    expect(first[kind?.id ?? '']).toBe(kind?.options[0]?.id);
    expect(plan.cards[1]?.properties[kind?.id ?? '']).toBe(
      plan.cards[2]?.properties[kind?.id ?? ''],
    );
    expect(plan.warnings.map((warning) => [warning.row, warning.code])).toEqual([
      [2, 'valueDropped'],
      [2, 'valueCut'],
      [3, 'valueCut'],
      [4, 'valueCut'],
    ]);
  });
});
