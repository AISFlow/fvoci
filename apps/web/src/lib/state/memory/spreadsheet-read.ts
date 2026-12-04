/**
 * A spreadsheet file read as a grid for the in-memory backend, as the server
 * reads it (`crates/server/src/app/import/spreadsheet/read.rs`): text in
 * UTF-8 or UTF-16 by its mark, else UTF-8, else CP949; its delimiter sniffed
 * from its first line; a workbook's sheet; and the same bounds and refusals.
 */
import type {
  SpreadsheetEncoding,
  SpreadsheetFormat,
  SpreadsheetWarning,
  SpreadsheetWarningCode,
} from '../spreadsheet-import-types.ts';

import { fail } from './refuse.ts';
import { trimWhite } from './spreadsheet-cells.ts';
import { readWorkbook, WorkbookRefusal } from './spreadsheet-xlsx.ts';

export const SPREADSHEET_BOUNDS = {
  bytes: 16 * 1024 * 1024,
  unpacked: 32 * 1024 * 1024,
  sheets: 32,
  columns: 64,
  rows: 5_000,
  cellBytes: 64 * 1024,
  textBytes: 32 * 1024 * 1024,
} as const;
const MAX_HEADER_CHARS = 200;
const MAX_WARNINGS = 100;

export interface GridRow {
  readonly number: number;
  readonly cells: string[];
}

export interface Grid {
  readonly format: SpreadsheetFormat;
  readonly encoding: SpreadsheetEncoding;
  readonly sheets: string[];
  readonly selectedSheet: string;
  readonly headers: string[];
  readonly rows: GridRow[];
  readonly skippedEmptyRows: number;
  readonly warnings: SpreadsheetWarning[];
}

/** Says something of the sheet, the first `MAX_WARNINGS` times; then once that there is more. */
export function warn(
  warnings: SpreadsheetWarning[],
  code: SpreadsheetWarningCode,
  message: string,
  row?: number,
  column?: number,
): void {
  if (warnings.length > MAX_WARNINGS) return;
  if (warnings.length === MAX_WARNINGS) {
    warnings.push({ code: 'more', message: 'more was read otherwise than it is written' });
    return;
  }
  warnings.push({
    code,
    message,
    ...(row === undefined ? {} : { row }),
    ...(column === undefined ? {} : { column }),
  });
}

const refuse = (reason: string, detail: string): never => fail(422, detail, { reason });

export function fileStem(fileName: string): string {
  const base = fileName.split(/[/\\]/).at(-1) ?? fileName;
  const dot = base.lastIndexOf('.');
  const stem = dot === -1 ? base : base.slice(0, dot);
  const kept = Array.from(stem.normalize('NFC')).filter((character) => {
    const code = character.charCodeAt(0);
    return code >= 0x20 && (code < 0x7f || code > 0x9f);
  });
  return trimWhite(kept.join(''));
}

export function columnLetters(index: number): string {
  let [letters, rest] = ['', index + 1];
  while (rest > 0) {
    letters = String.fromCharCode(65 + ((rest - 1) % 26)) + letters;
    rest = Math.floor((rest - 1) / 26);
  }
  return letters;
}

function decodeText(bytes: Uint8Array): { text: string; encoding: SpreadsheetEncoding } {
  const decode = (label: string, from: number): string | undefined => {
    try {
      return new TextDecoder(label, { fatal: true, ignoreBOM: true }).decode(bytes.subarray(from));
    } catch {
      return undefined;
    }
  };
  const [a, b, c] = [bytes[0], bytes[1], bytes[2]];
  const marked =
    a === 0xef && b === 0xbb && c === 0xbf
      ? (['utf-8', 3, 'utf8'] as const)
      : a === 0xff && b === 0xfe
        ? (['utf-16le', 2, 'utf16'] as const)
        : a === 0xfe && b === 0xff
          ? (['utf-16be', 2, 'utf16'] as const)
          : undefined;
  if (marked) {
    const text = decode(marked[0], marked[1]);
    if (text === undefined)
      refuse('spreadsheet_unreadable', `the file is not well-formed ${marked[0]}`);
    return { text: text ?? '', encoding: marked[2] };
  }
  const utf8 = decode('utf-8', 0);
  if (utf8 !== undefined) return { text: utf8, encoding: 'utf8' };
  const korean = decode('euc-kr', 0);
  if (korean === undefined) {
    refuse('spreadsheet_unreadable', 'the file is text neither in UTF-8 nor in CP949 (EUC-KR)');
  }
  return { text: korean ?? '', encoding: 'euc-kr' };
}

function sniffDelimiter(text: string): string {
  const counts = new Map([
    [',', 0],
    [';', 0],
    ['\t', 0],
  ]);
  let [quoted, something] = [false, false];
  for (const character of text) {
    if (character === '"') [quoted, something] = [!quoted, true];
    else if (!quoted && (character === '\n' || character === '\r')) {
      // A line with nothing in it is passed over: the first with something says.
      if (something) break;
      for (const key of counts.keys()) counts.set(key, 0);
    } else if (!quoted && counts.has(character))
      counts.set(character, (counts.get(character) ?? 0) + 1);
    else if (trimWhite(character) !== '') something = true;
  }
  const most = Math.max(...counts.values());
  if (most === 0) return ',';
  return [...counts].find(([, count]) => count === most)?.[0] ?? ',';
}

function tooWide(number: number): never {
  return refuse(
    'spreadsheet_too_large',
    `row ${number} has more than ${SPREADSHEET_BOUNDS.columns} columns`,
  );
}

function checkRow(cells: readonly string[], number: number): void {
  if (cells.length > SPREADSHEET_BOUNDS.columns) tooWide(number);
  const encoder = new TextEncoder();
  if (cells.some((cell) => encoder.encode(cell).byteLength > SPREADSHEET_BOUNDS.cellBytes)) {
    refuse('spreadsheet_too_large', `a cell of row ${number} holds more than 64 KiB`);
  }
}

/**
 * The records of the text as RFC 4180 reads them, numbered by the lines they start on.
 * Only the first 64 fields of a row are kept: one past them with something in it
 * refuses the sheet, and a blank one is let go, as the server reads them.
 */
function readTextRows(text: string, delimiter: string): GridRow[] {
  const rows: GridRow[] = [];
  let [at, line, number, nextLine] = [0, 1, 0, 1];
  const atEnd = (): boolean => at >= text.length;
  const newline = (): boolean => {
    if (text[at] === '\r') {
      at += text[at + 1] === '\n' ? 2 : 1;
    } else if (text[at] === '\n') {
      at += 1;
    } else {
      return false;
    }
    line += 1;
    return true;
  };
  while (!atEnd()) {
    if (newline()) continue;
    number += line - nextLine + 1;
    const cells: string[] = [];
    for (;;) {
      let cell = '';
      if (text[at] === '"') {
        at += 1;
        while (!atEnd()) {
          if (text[at] === '"') {
            if (text[at + 1] === '"') {
              cell += '"';
              at += 2;
              continue;
            }
            at += 1;
            break;
          }
          if (text[at] === '\n') line += 1;
          cell += text.charAt(at);
          at += 1;
        }
      }
      while (!atEnd() && text[at] !== delimiter && text[at] !== '\n' && text[at] !== '\r') {
        cell += text.charAt(at);
        at += 1;
      }
      if (cells.length < SPREADSHEET_BOUNDS.columns) cells.push(cell);
      else if (trimWhite(cell) !== '') tooWide(number);
      if (text[at] === delimiter) {
        at += 1;
        continue;
      }
      newline();
      break;
    }
    nextLine = line;
    while (cells.length > 0 && trimWhite(cells.at(-1) ?? '') === '') cells.pop();
    if (cells.length === 0) continue;
    checkRow(cells, number);
    if (rows.length > SPREADSHEET_BOUNDS.rows) {
      refuse(
        'spreadsheet_too_large',
        `the sheet has more than ${SPREADSHEET_BOUNDS.rows} rows below its header`,
      );
    }
    rows.push({ number, cells });
  }
  return rows;
}

function cleanCell(cell: string): [string, number] {
  let removed = 0;
  let kept = '';
  for (let at = 0; at < cell.length; at += 1) {
    const character = cell[at] ?? '';
    const code = character.charCodeAt(0);
    if (character === '\r') {
      if (cell[at + 1] !== '\n') kept += '\n';
    } else if (character === '\t' || character === '\n') {
      kept += character;
    } else if (code < 0x20 || (code >= 0x7f && code <= 0x9f) || code === 0xfeff) {
      removed += 1;
    } else {
      kept += character;
    }
  }
  return [kept.normalize('NFC'), removed];
}

function headersOf(header: GridRow, width: number, warnings: SpreadsheetWarning[]): string[] {
  const headers: string[] = [];
  for (let index = 0; index < width; index += 1) {
    const text = Array.from((header.cells[index] ?? '').split(/\s+/).filter(Boolean).join(' '))
      .slice(0, MAX_HEADER_CHARS)
      .join('');
    let base = text;
    if (text === '') {
      base = columnLetters(index);
      warn(
        warnings,
        'headerRenamed',
        `column ${base} has no header: it is named ${base}`,
        header.number,
        index,
      );
    }
    let [name, count] = [base, 1];
    while (headers.some((seen) => seen.toLowerCase() === name.toLowerCase())) {
      count += 1;
      name = `${base} (${count})`;
    }
    if (count > 1) {
      warn(
        warnings,
        'headerRenamed',
        `the header "${base}" is repeated: this one is named "${name}"`,
        header.number,
        index,
      );
    }
    headers.push(name);
  }
  return headers;
}

interface Source {
  rows: GridRow[];
  format: SpreadsheetFormat;
  encoding: SpreadsheetEncoding;
  sheets: string[];
  selected: string;
}

/** The rows of the sheet `sheet` as the file's format holds them, uncleaned; refused as the server does. */
async function readSource(
  fileName: string,
  bytes: Uint8Array,
  sheet: string | undefined,
  warnings: SpreadsheetWarning[],
): Promise<Source> {
  const stem = fileStem(fileName);
  const extension = fileName.includes('.') ? (fileName.split('.').at(-1) ?? '').toLowerCase() : '';
  const zip = bytes[0] === 0x50 && bytes[1] === 0x4b && bytes[2] === 0x03 && bytes[3] === 0x04;
  const compound = bytes[0] === 0xd0 && bytes[1] === 0xcf && bytes[2] === 0x11 && bytes[3] === 0xe0;
  if (compound) {
    const encrypted = new TextDecoder('utf-16le').decode(bytes).includes('EncryptedPackage');
    if (encrypted) refuse('spreadsheet_encrypted', 'the workbook is encrypted with a password');
    refuse(
      'spreadsheet_unsupported',
      'the file is a workbook of Excel 97–2003 (.xls): save it as .xlsx or .csv',
    );
  }
  if (zip) {
    let workbook;
    try {
      workbook = await readWorkbook(bytes, sheet, SPREADSHEET_BOUNDS);
    } catch (error) {
      if (!(error instanceof WorkbookRefusal)) throw error;
      if (error.why === 'noSheet')
        refuse('spreadsheet_sheet_missing', `the workbook has no sheet named "${sheet ?? ''}"`);
      if (error.why === 'tooLarge' || error.why === 'unpacked')
        refuse('spreadsheet_too_large', 'the workbook is larger than an import reads');
      if (error.why === 'notWorkbook')
        refuse('spreadsheet_unsupported', 'the file is no .xlsx workbook');
      return refuse('spreadsheet_unreadable', 'the workbook is corrupt');
    }
    for (const name of workbook.passedOver)
      warn(warnings, 'other', `the sheet "${name}" was passed over: it is past a bound`);
    if (workbook.formulas > 0) {
      warn(
        warnings,
        'formulaValue',
        `${workbook.formulas} cells hold formulas: the values they had when the workbook was last saved are read`,
      );
    }
    return { ...workbook, format: 'xlsx', encoding: 'utf8' };
  }
  if (['xlsx', 'xlsm'].includes(extension)) {
    return refuse('spreadsheet_unreadable', 'the file is no .xlsx workbook: it is no ZIP archive');
  }
  if (!['tsv', 'tab', 'csv', 'txt', ''].includes(extension)) {
    return refuse(
      'spreadsheet_unsupported',
      `a .${extension} file is no spreadsheet the server reads: send .csv, .tsv or .xlsx`,
    );
  }
  const { text, encoding } = decodeText(bytes);
  const delimiter = extension === 'tsv' || extension === 'tab' ? '\t' : sniffDelimiter(text);
  if (sheet !== undefined && sheet.normalize('NFC') !== stem) {
    refuse('spreadsheet_sheet_missing', `the file has no sheet named "${sheet}"`);
  }
  return {
    rows: readTextRows(text, delimiter),
    format: delimiter === '\t' ? 'tsv' : 'csv',
    encoding,
    sheets: [stem],
    selected: stem,
  };
}

/** The sheet `sheet` of the file (a text's one is named by its file) as a grid; 413 or 422 as the server. */
export async function readGrid(
  fileName: string,
  bytes: Uint8Array,
  sheet: string | undefined,
): Promise<Grid> {
  if (bytes.byteLength > SPREADSHEET_BOUNDS.bytes) {
    fail(413, 'the file is larger than 16 MiB', {
      reason: 'file_too_large',
      limit: SPREADSHEET_BOUNDS.bytes,
    });
  }
  const warnings: SpreadsheetWarning[] = [];
  const source = await readSource(fileName, bytes, sheet, warnings);
  let [removed, firstRow] = [0, undefined as number | undefined];
  const encoder = new TextEncoder();
  const rows: GridRow[] = [];
  for (const row of source.rows) {
    const cells = row.cells.map((cell, column) => {
      const [text, count] = cleanCell(cell);
      if (count > 0) [removed, firstRow] = [removed + count, firstRow ?? row.number];
      if (encoder.encode(text).byteLength > SPREADSHEET_BOUNDS.cellBytes)
        refuse(
          'spreadsheet_too_large',
          `the cell of row ${row.number}, column ${column + 1} holds more than 64 KiB in NFC`,
        );
      return text;
    });
    // A row cleaning leaves with nothing in it goes; the others keep their numbers.
    while (cells.length > 0 && trimWhite(cells.at(-1) ?? '') === '') cells.pop();
    if (cells.length > 0) rows.push({ number: row.number, cells });
  }
  if (removed > 0)
    warn(warnings, 'controlCharacters', `${removed} control characters were removed`, firstRow);
  const header = rows.shift();
  if (!header)
    return refuse('spreadsheet_empty', `the sheet "${source.selected}" has nothing in it`);
  const width = Math.max(header.cells.length, ...rows.map((row) => row.cells.length));
  const headers = headersOf(header, width, warnings);
  const last = rows.at(-1);
  return {
    format: source.format,
    encoding: source.encoding,
    sheets: source.sheets,
    selectedSheet: source.selected,
    headers,
    rows,
    skippedEmptyRows: last ? Math.max(0, last.number - header.number - rows.length) : 0,
    warnings,
  };
}
