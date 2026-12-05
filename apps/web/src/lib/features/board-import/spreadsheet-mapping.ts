/**
 * What the spreadsheet import dialog maps each column of a sheet to, and
 * what it says of a refusal: kept apart from the dialog so it is tested
 * without one. A column becomes the cards' title or body, one of the board's
 * properties (adding to a board), a new property of a type, or nothing.
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import type { PropertyTemplate } from '$lib/logic/wire.ts';
import { isBackendError } from '$lib/state/backend.ts';
import {
  IMPORTABLE_TYPES,
  isImportableType,
  type ColumnMapping,
  type ImportableType,
  type SpreadsheetPreview,
  type SpreadsheetWarning,
} from '$lib/state/spreadsheet-import-types.ts';

/** What the file input takes: the extensions and the media types of CSV, TSV and XLSX. */
export const SPREADSHEET_ACCEPT =
  '.csv,.tsv,.xlsx,text/csv,text/tab-separated-values,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';

/** The rows the dialog shows of the sheet. */
export const PREVIEW_SHOWN_ROWS = 5;

export type ImportMode = 'append' | 'new';

/** What a column becomes: `property:<id>` one of the board's. */
export type ColumnChoice = 'title' | 'body' | 'skip' | 'new' | `property:${string}`;

export interface ColumnRow {
  readonly index: number;
  readonly header: string;
  choice: ColumnChoice;
  /** The type of a new property. */
  type: ImportableType;
  /** The name of a new property. */
  name: string;
}

export const NEW_PROPERTY_TYPES: readonly ImportableType[] = IMPORTABLE_TYPES;

/** The names of the kinds a column can become, as the card's property menu names them. */
const TYPE_NAMES: Record<ImportableType, () => string> = {
  text: m['PropertyType.Text'],
  number: m['PropertyType.Number'],
  select: m['PropertyType.Select'],
  multiSelect: m['PropertyType.MultiSelect'],
  date: m['PropertyType.Date'],
  checkbox: m['PropertyType.Checkbox'],
  url: m['PropertyType.Url'],
  email: m['PropertyType.Email'],
  phone: m['PropertyType.Phone'],
};

export function importableTypeName(type: ImportableType): string {
  return TYPE_NAMES[type]();
}

/** The board's properties a column can fill. */
export function fillableProperties(properties: readonly PropertyTemplate[]): PropertyTemplate[] {
  return properties.filter((property) => isImportableType(property.type));
}

const key = (text: string): string => text.normalize('NFC').trim().toLowerCase();

/**
 * The rows of the columns as inferred. Adding to a board, a column named as
 * one of its properties of a type a sheet fills goes to that property.
 */
export function initialRows(
  preview: SpreadsheetPreview,
  properties: readonly PropertyTemplate[],
  mode: ImportMode,
): ColumnRow[] {
  const fillable = mode === 'append' ? fillableProperties(properties) : [];
  const taken = new Set<string>();
  return preview.inferredColumns.map((column) => {
    const type = isImportableType(column.propertyType) ? column.propertyType : 'text';
    const row: ColumnRow = {
      index: column.index,
      header: column.header,
      choice: 'new',
      type,
      name: column.header,
    };
    if (column.target === 'title' || column.target === 'body' || column.target === 'skip') {
      row.choice = column.target;
      return row;
    }
    const same = fillable.find(
      (property) => key(property.name) === key(column.header) && !taken.has(property.id),
    );
    if (same) {
      taken.add(same.id);
      row.choice = `property:${same.id}`;
    }
    return row;
  });
}

/** The rows fitted to another mode: a new board has no properties to map to. */
export function rowsForMode(
  rows: readonly ColumnRow[],
  preview: SpreadsheetPreview,
  properties: readonly PropertyTemplate[],
  mode: ImportMode,
): ColumnRow[] {
  if (mode === 'append') return initialRows(preview, properties, mode);
  return rows.map((row) =>
    row.choice.startsWith('property:') ? { ...row, choice: 'new' } : { ...row },
  );
}

export function mappingsOf(rows: readonly ColumnRow[]): ColumnMapping[] {
  return rows.map((row): ColumnMapping => {
    if (row.choice.startsWith('property:')) {
      return {
        column: row.index,
        target: 'property',
        propertyId: row.choice.slice('property:'.length),
      };
    }
    if (row.choice === 'new') {
      const name = row.name.trim();
      return {
        column: row.index,
        target: 'newProperty',
        propertyType: row.type,
        ...(name === '' ? {} : { name }),
      };
    }
    return { column: row.index, target: row.choice as 'title' | 'body' | 'skip' };
  });
}

/** What keeps the rows from being imported, said; undefined when nothing does. */
export function rowsProblem(rows: readonly ColumnRow[]): string | undefined {
  const count = (choice: ColumnChoice): number =>
    rows.filter((row) => row.choice === choice).length;
  if (count('title') > 1) return m.board_import_two_titles();
  if (count('body') > 1) return m.board_import_two_bodies();
  const properties = rows
    .filter((row) => row.choice.startsWith('property:'))
    .map((row) => row.choice);
  if (new Set(properties).size !== properties.length) return m.board_import_same_property();
  if (rows.every((row) => row.choice === 'skip')) return m.board_import_nothing_mapped();
  return undefined;
}

/** A file's name without its extension, in NFC: a new board's title when none is given. */
export function fileStemOf(fileName: string): string {
  const base = fileName.split(/[/\\]/).at(-1) ?? fileName;
  const dot = base.lastIndexOf('.');
  return (dot > 0 ? base.slice(0, dot) : base).normalize('NFC').trim();
}

/** The rows shown of the sheet: as wide as its headers. */
export function shownRows(preview: SpreadsheetPreview): string[][] {
  return preview.sampleRows
    .slice(0, PREVIEW_SHOWN_ROWS)
    .map((row) => preview.headers.map((_, index) => row[index] ?? ''));
}

/** A warning as the dialog lists it: where it is, then what. */
export function warningLine(warning: SpreadsheetWarning): string {
  if (warning.row !== undefined)
    return m.board_import_warning_row({ row: warning.row, message: warning.message });
  return warning.message;
}

/** What a refusal of the server means to the reader. */
export function importErrorText(error: unknown): string {
  if (!isBackendError(error)) return m.board_import_error_generic();
  switch (error.reason) {
    case 'spreadsheet_unsupported':
      return m.board_import_error_unsupported();
    case 'spreadsheet_encrypted':
      return m.board_import_error_encrypted();
    case 'spreadsheet_unreadable':
      return m.board_import_error_unreadable();
    case 'spreadsheet_too_large':
      return m.board_import_error_too_large();
    case 'spreadsheet_sheet_missing':
      return m.board_import_error_sheet();
    case 'spreadsheet_empty':
      return m.board_import_error_empty();
    case 'file_too_large':
      return m.board_import_error_file_too_large();
    default:
      break;
  }
  if (error.status === 403) return m.board_import_error_forbidden();
  if (error.status === 404) return m.board_import_error_gone();
  if (error.status === 409) return m.board_import_error_changed();
  if (
    error.status === 400 &&
    error.errors.some((entry) => entry.pointer?.startsWith('/columns/'))
  ) {
    return m.board_import_error_mapping();
  }
  return m.board_import_error_generic();
}
