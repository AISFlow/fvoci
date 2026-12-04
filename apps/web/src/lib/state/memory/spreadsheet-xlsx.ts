/**
 * The cells of a workbook's sheet as text, for the in-memory backend, as the
 * server reads them (`crates/server/src/file_text/xlsx_structured`): shared
 * and inline strings, booleans as `TRUE`/`FALSE`, and numbers in a date or
 * time format as `YYYY-MM-DD`, `HH:MM[:SS]` or both, in the 1900 or 1904
 * date system. What it unpacks is bounded as the server's budget bounds it.
 */
import { SaxesParser } from 'saxes';

import { zipEntries, type ZipEntry } from '../../file-viewer/zip-directory.ts';

import { inflateRawWithin } from './file-versions-diff.ts';
import {
  builtinFormat,
  customFormat,
  kindFor,
  type Kind,
  type NumberFormat,
} from './spreadsheet-xlsx-format.ts';
import { trimWhite } from './spreadsheet-cells.ts';

/**
 * Why a workbook is not read; the caller answers each as the server does.
 * `notWorkbook` is a sound ZIP archive with no workbook in it (a `.docx`);
 * `tooLarge` a bound of one sheet, which another may keep; `unpacked` the
 * budget of the whole workbook.
 */
type Refused = 'unreadable' | 'tooLarge' | 'unpacked' | 'noSheet' | 'notWorkbook';

export class WorkbookRefusal extends Error {
  readonly why: Refused;

  constructor(why: Refused) {
    super(why);
    this.why = why;
  }
}

export interface WorkbookSheet {
  readonly sheets: string[];
  readonly selected: string;
  /** The rows with a cell, by the number the sheet gives them. */
  readonly rows: { number: number; cells: string[] }[];
  readonly formulas: number;
  /** The visible sheets before it past a bound of their own, passed over for it. */
  readonly passedOver: string[];
}

export interface WorkbookBounds {
  readonly unpacked: number;
  readonly sheets: number;
  readonly columns: number;
  readonly rows: number;
  readonly cellBytes: number;
  /** The most bytes of text a sheet's cells hold together. */
  readonly textBytes: number;
}

const MAX_SERIAL_DAY = 2_958_465;

const pad = (value: number): string => String(value).padStart(2, '0');

/** A time as `HH:MM[:SS]`: of a day, or a span of as many hours as it has (`36:00`). */
function clock(seconds: number): string {
  const [hours, minutes, rest] = [
    Math.floor(seconds / 3600),
    Math.floor((seconds % 3600) / 60),
    seconds % 60,
  ];
  return rest === 0
    ? `${pad(hours)}:${pad(minutes)}`
    : `${pad(hours)}:${pad(minutes)}:${pad(rest)}`;
}

function serialDay(value: number, date1904: boolean): string | undefined {
  const days = Math.trunc(value);
  let start: number;
  if (date1904) start = Date.UTC(1904, 0, 1);
  else if (days <= 0) return undefined;
  else if (days === 60) return '1900-02-29';
  else start = days < 60 ? Date.UTC(1899, 11, 31) : Date.UTC(1899, 11, 30);
  const day = new Date(start + days * 86_400_000);
  return `${String(day.getUTCFullYear()).padStart(4, '0')}-${pad(day.getUTCMonth() + 1)}-${pad(day.getUTCDate())}`;
}

/**
 * A number as a spreadsheet shows it, to the 15 significant digits it keeps
 * (`0.30000000000000004` is `0.3`): the digits of its shortest form rounded half
 * up, as the server rounds them. As written where that changes nothing, for a
 * whole number (an ID of 16 digits keeps its last), and where the rounded form
 * would take an exponent (below 1e-6, from 1e21).
 */
function shownNumber(raw: string): string {
  const value = Number(raw);
  if (!Number.isFinite(value) || Number.isInteger(value)) return raw;
  const [mantissa = '', exponent = ''] = Math.abs(value).toExponential().split('e');
  const digits = mantissa.replace('.', '');
  if (digits.length <= 15) return raw;
  const kept = Number(digits.slice(0, 15)) + (Number(digits[15]) >= 5 ? 1 : 0);
  const rounded = Number(`${value < 0 ? '-' : ''}${kept}e${Number(exponent) - 14}`);
  const magnitude = Math.abs(rounded);
  if (magnitude < 1e-6 || magnitude >= 1e21) return raw;
  return String(rounded);
}

function numberText(raw: string, kind: Kind, date1904: boolean): string {
  if (raw === '') return raw;
  if (kind === 'number') return shownNumber(raw);
  const value = Number(raw);
  if (!Number.isFinite(value) || value < 0 || value > MAX_SERIAL_DAY) return raw;
  if (kind === 'elapsed') return clock(Math.round(value * 86_400));
  const seconds = Math.min(Math.round((value - Math.trunc(value)) * 86_400), 86_399);
  if (kind === 'time') return clock(seconds);
  const day = serialDay(value, date1904);
  if (day === undefined) return raw;
  return kind === 'dateTime' ? `${day} ${clock(seconds)}` : day;
}

type Open = (name: string, attributes: Record<string, string>) => void;

/** Reads a part's XML; names and attributes by their local names. Throws on what is not XML. */
function readXml(
  text: string,
  open: Open,
  close?: (name: string) => void,
  onText?: (text: string) => void,
): void {
  const parser = new SaxesParser({ position: false });
  const local = (name: string): string => name.slice(name.indexOf(':') + 1);
  parser.on('opentag', (tag) => {
    const attributes: Record<string, string> = {};
    for (const [key, value] of Object.entries(tag.attributes))
      attributes[local(key)] = String(value);
    open(local(tag.name), attributes);
  });
  if (close)
    parser.on('closetag', (tag) => {
      close(local(tag.name));
    });
  if (onText) {
    parser.on('text', onText);
    parser.on('cdata', onText);
  }
  const errors: Error[] = [];
  parser.on('error', (error) => {
    errors.push(error);
  });
  parser.write(text);
  if (errors.length === 0) parser.close();
  if (errors.length > 0) throw new WorkbookRefusal('unreadable');
}

class Package {
  readonly #bytes: Uint8Array;
  readonly #entries: Map<string, ZipEntry>;
  #budget: number;

  constructor(bytes: Uint8Array, entries: ZipEntry[], budget: number) {
    this.#bytes = bytes;
    this.#entries = new Map(entries.map((entry) => [entry.name, entry]));
    this.#budget = budget;
  }

  has(name: string): boolean {
    return this.#entries.has(name);
  }

  async part(name: string): Promise<string | undefined> {
    const entry = this.#entries.get(name);
    if (!entry) return undefined;
    if (entry.flags & 1) throw new WorkbookRefusal('unreadable');
    const view = new DataView(this.#bytes.buffer, this.#bytes.byteOffset, this.#bytes.byteLength);
    const at = entry.offset;
    if (at + 30 > this.#bytes.byteLength) throw new WorkbookRefusal('unreadable');
    const start = at + 30 + view.getUint16(at + 26, true) + view.getUint16(at + 28, true);
    const packed = this.#bytes.subarray(start, start + entry.compressedSize);
    if (entry.method !== 0 && entry.method !== 8) throw new WorkbookRefusal('unreadable');
    // Past the budget is too large; a stream that is no DEFLATE is corrupt.
    const plain = entry.method === 0 ? packed : await inflateRawWithin(packed, this.#budget);
    if (plain === 'corrupt') throw new WorkbookRefusal('unreadable');
    if (plain === 'tooLarge' || plain.byteLength > this.#budget)
      throw new WorkbookRefusal('unpacked');
    this.#budget -= plain.byteLength;
    return new TextDecoder().decode(plain);
  }
}

function resolve(base: string, target: string): string {
  if (target.startsWith('/')) return target.slice(1);
  const parts = base.split('/').slice(0, -1);
  for (const piece of target.split('/')) {
    if (piece === '..') parts.pop();
    else if (piece !== '.' && piece !== '') parts.push(piece);
  }
  return parts.join('/');
}

/**
 * The parts the part `of` links to, by identifier with the type of the link,
 * and by type the first of each.
 */
async function relationships(
  pkg: Package,
  of: string,
): Promise<{ byId: Map<string, { part: string; type: string }>; byType: Map<string, string> }> {
  const slash = of.lastIndexOf('/');
  const name = `${of.slice(0, slash + 1)}_rels/${of.slice(slash + 1)}.rels`;
  const byId = new Map<string, { part: string; type: string }>();
  const byType = new Map<string, string>();
  const text = await pkg.part(name);
  if (text !== undefined) {
    readXml(text, (tag, attributes) => {
      if (tag !== 'Relationship' || !attributes.Id || !attributes.Target) return;
      const part = resolve(of, attributes.Target);
      const type = (attributes.Type ?? '').split('/').at(-1) ?? '';
      byId.set(attributes.Id, { part, type });
      if (!byType.has(type)) byType.set(type, part);
    });
  }
  return { byId, byType };
}

interface Context {
  readonly shared: string[];
  readonly formats: NumberFormat[];
  readonly date1904: boolean;
}

async function sharedStrings(pkg: Package, part: string | undefined): Promise<string[]> {
  const text = part === undefined ? undefined : await pkg.part(part);
  const strings: string[] = [];
  if (text === undefined) return strings;
  let [current, inText, phonetic] = ['', false, 0];
  readXml(
    text,
    (tag) => {
      if (tag === 'si') current = '';
      else if (tag === 't') inText = true;
      else if (tag === 'rPh') phonetic += 1;
    },
    (tag) => {
      if (tag === 'si') strings.push(current);
      else if (tag === 't') inText = false;
      else if (tag === 'rPh') phonetic -= 1;
    },
    (piece) => {
      if (inText && phonetic === 0) current += piece;
    },
  );
  return strings;
}

async function numberFormats(pkg: Package, part: string | undefined): Promise<NumberFormat[]> {
  const text = part === undefined ? undefined : await pkg.part(part);
  const formats: NumberFormat[] = [];
  if (text === undefined) return formats;
  const own = new Map<number, string>();
  let inCellXfs = false;
  readXml(
    text,
    (tag, attributes) => {
      if (tag === 'numFmt') own.set(Number(attributes.numFmtId), attributes.formatCode ?? '');
      else if (tag === 'cellXfs') inCellXfs = true;
      else if (tag === 'xf' && inCellXfs) {
        const id = Number(attributes.numFmtId ?? '0');
        const code = own.get(id);
        formats.push(code === undefined ? builtinFormat(id) : customFormat(code));
      }
    },
    (tag) => {
      if (tag === 'cellXfs') inCellXfs = false;
    },
  );
  return formats;
}

function columnOf(reference: string): number | undefined {
  const letters = /^([A-Z]{1,3})[0-9]*$/.exec(reference.toUpperCase())?.[1];
  if (!letters) return undefined;
  return (
    Array.from(letters).reduce((index, letter) => index * 26 + letter.charCodeAt(0) - 64, 0) - 1
  );
}

function readSheet(
  text: string,
  context: Context,
  bounds: WorkbookBounds,
): WorkbookSheet['rows'] & { formulas?: number } {
  const rows: { number: number; cells: string[] }[] & { formulas?: number } = [];
  let row: { number: number; cells: string[] } | undefined;
  let cell:
    { column: number; type: string; style: number; text: string; formula: boolean } | undefined;
  let [reading, phonetic, nextRow, nextColumn, formulas, textBytes] = [false, 0, 1, 0, 0, 0];
  const encoder = new TextEncoder();
  readXml(
    text,
    (tag, attributes) => {
      if (tag === 'row') {
        const number = Number(attributes.r ?? nextRow);
        row = { number, cells: [] };
        [nextRow, nextColumn] = [number + 1, 0];
      } else if (tag === 'c' && row) {
        const column = attributes.r === undefined ? nextColumn : columnOf(attributes.r);
        if (column === undefined) throw new WorkbookRefusal('unreadable');
        nextColumn = column + 1;
        cell = {
          column,
          type: attributes.t ?? 'n',
          style: Number(attributes.s ?? 0),
          text: '',
          formula: false,
        };
      } else if (tag === 'f' && cell) cell.formula = true;
      else if ((tag === 'v' || tag === 't') && cell) reading = true;
      else if (tag === 'rPh') phonetic += 1;
    },
    (tag) => {
      if (tag === 'v' || tag === 't') reading = false;
      else if (tag === 'rPh') phonetic -= 1;
      else if (tag === 'c' && cell && row) {
        const shown = cellText(cell, context);
        if (shown === undefined) throw new WorkbookRefusal('unreadable');
        if (cell.formula) formulas += 1;
        if (trimWhite(shown) !== '') {
          if (cell.column >= bounds.columns) throw new WorkbookRefusal('tooLarge');
          const size = encoder.encode(shown).byteLength;
          textBytes += size;
          if (size > bounds.cellBytes || textBytes > bounds.textBytes)
            throw new WorkbookRefusal('tooLarge');
          while (row.cells.length < cell.column) row.cells.push('');
          row.cells[cell.column] = shown;
        }
        cell = undefined;
      } else if (tag === 'row' && row) {
        if (row.cells.length > 0) {
          // The header and `bounds.rows` rows below it.
          if (rows.length > bounds.rows) throw new WorkbookRefusal('tooLarge');
          rows.push(row);
        }
        row = undefined;
      }
    },
    (piece) => {
      if (reading && cell && phonetic === 0) cell.text += piece;
    },
  );
  rows.formulas = formulas;
  return rows;
}

/**
 * Text with OOXML's `_xHHHH_` escapes undone in one pass (`_x000D_` is a
 * carriage return, `_x005F_` an underscore); an escape of a surrogate stays.
 */
function unescapeText(text: string): string {
  if (!text.includes('_x')) return text;
  return text.replace(/_x([0-9A-Fa-f]{4})_/g, (escape, hex: string) => {
    const code = Number.parseInt(hex, 16);
    return code >= 0xd800 && code <= 0xdfff ? escape : String.fromCharCode(code);
  });
}

/** The text a cell shows; none for a shared string it names that is not there. */
function cellText(
  cell: { type: string; style: number; text: string },
  context: Context,
): string | undefined {
  const raw = cell.text;
  switch (cell.type) {
    case 's': {
      const index = trimWhite(raw);
      if (index === '') return '';
      const shared = /^\+?[0-9]+$/.test(index) ? context.shared[Number(index)] : undefined;
      return shared === undefined ? undefined : unescapeText(shared);
    }
    case 'b':
      return trimWhite(raw) === ''
        ? ''
        : trimWhite(raw) === '1' || trimWhite(raw) === 'true'
          ? 'TRUE'
          : 'FALSE';
    case 'inlineStr':
    case 'str':
      return unescapeText(raw);
    case 'e':
    case 'd':
      return raw;
    default: {
      const number = trimWhite(raw);
      const format = context.formats[cell.style];
      return numberText(number, format ? kindFor(format, number) : 'number', context.date1904);
    }
  }
}

/**
 * Whether a sheet has something in it once a reader leaves out the control
 * characters and the byte order marks its cells hold, as the server asks: a
 * sheet of nothing else is passed over as one with no cells is.
 */
function hasSomething(rows: readonly { cells: readonly string[] }[]): boolean {
  // eslint-disable-next-line no-control-regex
  const nothing = /^[\p{Cc}\p{White_Space}\uFEFF]*$/u;
  return rows.some((row) => row.cells.some((cell) => !nothing.test(cell)));
}

/** The sheet `asked` of the workbook, or its first visible sheet with something in it. */
export async function readWorkbook(
  bytes: Uint8Array,
  asked: string | undefined,
  bounds: WorkbookBounds,
): Promise<WorkbookSheet> {
  const entries = zipEntries(bytes);
  if (!entries) throw new WorkbookRefusal('unreadable');
  const pkg = new Package(bytes, entries, bounds.unpacked);
  const office = (await relationships(pkg, '')).byType.get('officeDocument') ?? 'xl/workbook.xml';
  if (!pkg.has(office)) throw new WorkbookRefusal('notWorkbook');
  const workbookText = (await pkg.part(office)) ?? '';
  const links = await relationships(pkg, office);
  const sheets: { name: string; part: string; hidden: boolean }[] = [];
  let date1904 = false;
  let rooted = false;
  readXml(workbookText, (tag, attributes) => {
    // A part whose first element is no `<workbook>` (a `.docx`'s) is no workbook.
    if (!rooted && tag !== 'workbook') throw new WorkbookRefusal('notWorkbook');
    rooted = true;
    if (tag === 'workbookPr')
      date1904 = attributes.date1904 === '1' || attributes.date1904 === 'true';
    if (tag === 'sheet') {
      if (sheets.length === bounds.sheets) throw new WorkbookRefusal('unpacked');
      // A chart sheet, or a link to no worksheet, is no sheet of cells.
      const link = links.byId.get(attributes.id ?? '');
      if (link?.type === 'worksheet')
        sheets.push({
          name: (attributes.name ?? '').normalize('NFC'),
          part: link.part,
          hidden: !!attributes.state && attributes.state !== 'visible',
        });
    }
  });
  const context: Context = {
    shared: await sharedStrings(pkg, links.byType.get('sharedStrings')),
    formats: await numberFormats(pkg, links.byType.get('styles')),
    date1904,
  };
  const names = sheets.map((sheet) => sheet.name);
  const read = async (part: string) => readSheet((await pkg.part(part)) ?? '', context, bounds);
  if (asked !== undefined) {
    const sheet = sheets.find((each) => each.name === asked.normalize('NFC'));
    if (!sheet) throw new WorkbookRefusal('noSheet');
    const rows = await read(sheet.part);
    return {
      sheets: names,
      selected: sheet.name,
      rows,
      formulas: rows.formulas ?? 0,
      passedOver: [],
    };
  }
  const first = sheets[0];
  if (!first) throw new WorkbookRefusal('noSheet');
  // A visible sheet past a bound of its own is passed over for the next that fits.
  const passedOver: string[] = [];
  let bound: WorkbookRefusal | undefined;
  for (const sheet of sheets.filter((each) => !each.hidden)) {
    try {
      const rows = await read(sheet.part);
      if (hasSomething(rows))
        return {
          sheets: names,
          selected: sheet.name,
          rows,
          formulas: rows.formulas ?? 0,
          passedOver,
        };
    } catch (error) {
      if (!(error instanceof WorkbookRefusal) || error.why !== 'tooLarge') throw error;
      passedOver.push(sheet.name);
      bound ??= error;
    }
  }
  if (bound) throw bound;
  // No visible sheet has cells: the first is read, hidden as it may be.
  const rows = first.hidden ? await read(first.part) : [];
  return {
    sheets: names,
    selected: first.name,
    rows,
    formulas: rows.formulas ?? 0,
    passedOver: [],
  };
}
