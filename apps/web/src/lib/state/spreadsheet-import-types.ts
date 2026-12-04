/**
 * Spreadsheets (`.csv`, `.tsv`, `.xlsx`) read as the cards of a board, across
 * the backend boundary: the preview of a sheet with what each column is
 * inferred as, a new board made of it, and its rows added to a board.
 */
import type { Container, PropertyType } from '../logic/wire.ts';

export type SpreadsheetFormat = 'csv' | 'tsv' | 'xlsx';
export type SpreadsheetEncoding = 'utf8' | 'utf16' | 'euc-kr';

/** What a column of a sheet becomes: the cards' titles or bodies, a property, or nothing. */
export type ColumnTarget = 'title' | 'property' | 'newProperty' | 'body' | 'skip';

/** The types a column's values can be read as (the others take no values from a sheet). */
export const IMPORTABLE_TYPES = [
  'text',
  'number',
  'select',
  'multiSelect',
  'date',
  'checkbox',
  'url',
  'email',
  'phone',
] as const satisfies readonly PropertyType[];
export type ImportableType = (typeof IMPORTABLE_TYPES)[number];

export function isImportableType(type: PropertyType): type is ImportableType {
  return (IMPORTABLE_TYPES as readonly PropertyType[]).includes(type);
}

export type SpreadsheetWarningCode =
  | 'controlCharacters'
  | 'headerRenamed'
  | 'titleCut'
  | 'valueCut'
  | 'valueDropped'
  | 'optionLimit'
  | 'formulaValue'
  | 'bodyDropped'
  | 'more'
  | 'other';

/** Something of the sheet that was read otherwise than it is written; `row` as the sheet numbers it. */
export interface SpreadsheetWarning {
  readonly code: SpreadsheetWarningCode;
  readonly row?: number;
  readonly column?: number;
  readonly message: string;
}

/** What a column is read as when nobody says otherwise. */
export interface InferredColumn {
  readonly index: number;
  readonly header: string;
  readonly target: ColumnTarget;
  readonly propertyType: PropertyType;
  /** The labels of a `select` or `multiSelect`, in the order they come. */
  readonly options: readonly string[];
}

/** A sheet as read, before anything is made of it. */
export interface SpreadsheetPreview {
  readonly fileName: string;
  readonly format: SpreadsheetFormat;
  readonly encoding: SpreadsheetEncoding;
  /** The names of the workbook's sheets; a text file's one is named by its file. */
  readonly sheets: readonly string[];
  readonly selectedSheet: string;
  readonly headers: readonly string[];
  /** The first rows of the sheet, as wide as its headers. */
  readonly sampleRows: readonly (readonly string[])[];
  readonly inferredColumns: readonly InferredColumn[];
  /** The rows with something in them, under the headers. */
  readonly totalRows: number;
  readonly warnings: readonly SpreadsheetWarning[];
}

/** What the `column`th column of the sheet becomes. */
export interface ColumnMapping {
  readonly column: number;
  readonly target: ColumnTarget;
  /** `property`: the board's property. */
  readonly propertyId?: string;
  /** `newProperty`: its name; left out, the column's header. */
  readonly name?: string;
  /** `newProperty`: its type; left out, text. */
  readonly propertyType?: PropertyType;
}

export interface SpreadsheetImportOptions {
  readonly sheet?: string;
  /** A new board's title; left out, the file's name. */
  readonly boardTitle?: string;
  /** Left out or empty, the columns as they are inferred. */
  readonly columns?: readonly ColumnMapping[];
}

/** What reading a sheet into a board made. */
export interface SpreadsheetImported {
  /** The board as it is after it. */
  readonly board: Container;
  readonly boardId: string;
  readonly createdCardIds: readonly string[];
  readonly importedCount: number;
  /** The rows passed over for having nothing in the columns mapped. */
  readonly skippedEmptyRows: number;
  readonly warnings: readonly SpreadsheetWarning[];
}

export interface SpreadsheetBoardImported extends SpreadsheetImported {
  /** Its table of every card, the view to open. */
  readonly viewId: string;
}

export interface SpreadsheetCardsImported extends SpreadsheetImported {
  readonly addedPropertyIds: readonly string[];
}

export interface SpreadsheetImports {
  /**
   * Reads a sheet of the file and writes nothing. With `boardId`, for that
   * board's editors; without, for who may make a board in the workspace. A
   * file the server does not read is 422 (`spreadsheet_unsupported`,
   * `spreadsheet_encrypted`, `spreadsheet_unreadable`, `spreadsheet_too_large`,
   * `spreadsheet_sheet_missing`, `spreadsheet_empty`); one past 16 MiB 413.
   */
  previewSpreadsheet(
    workspaceId: string,
    file: File,
    request?: { readonly sheet?: string; readonly boardId?: string },
  ): Promise<SpreadsheetPreview>;
  /** Makes a private board of the sheet, with a table and, by its first select, a kanban. */
  importSpreadsheetBoard(
    workspaceId: string,
    file: File,
    options?: SpreadsheetImportOptions,
  ): Promise<SpreadsheetBoardImported>;
  /**
   * Adds the sheet's rows to the board as cards, after its last, in one
   * write. A mapping that names no column or property is 400 at
   * `/columns/N`; a property changed meanwhile 409; a new property, for one
   * who may not change the board's properties, 403.
   */
  importSpreadsheetCards(
    boardId: string,
    file: File,
    options?: SpreadsheetImportOptions,
  ): Promise<SpreadsheetCardsImported>;
}

export interface SpreadsheetImportsOfBackend {
  readonly spreadsheets?: SpreadsheetImports;
}
