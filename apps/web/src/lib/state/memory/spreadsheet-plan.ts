/**
 * The columns of a grid mapped, and the cards and properties its rows make,
 * for the in-memory backend, as the server makes them
 * (`crates/server/src/app/import/spreadsheet/columns.rs`,
 * `crates/model/src/spreadsheet_import/plan.rs`): checked mappings refused at
 * `/columns/N`, options matched without case and added at most 100 a
 * property, values of each type or dropped with a warning.
 */
import { markdownToBlocks } from '../../editor/markdown.ts';
import type { DocNode } from '../../editor/schema.ts';
import type {
  PropertyColor,
  PropertyOption,
  PropertyTemplate,
  PropertyType,
} from '../../logic/wire.ts';
import {
  isImportableType,
  type ColumnMapping,
  type InferredColumn,
  type SpreadsheetPreview,
  type SpreadsheetWarning,
} from '../spreadsheet-import-types.ts';

import { fail } from './refuse.ts';
import {
  chooseTitleColumn,
  inferColumn,
  isEmailAddress,
  parseCheckbox,
  parseDay,
  parseNumber,
  splitChoices,
  trimWhite,
  hasWhite,
} from './spreadsheet-cells.ts';
import { warn, type Grid } from './spreadsheet-read.ts';

const INFERENCE_ROWS = 200;
const PREVIEW_ROWS = 10;
const MAX_NEW_OPTIONS = 100;
const MAX_HEADER_CHARS = 200;
const TITLE_MAX_CHARS = 255;
const MAX_CHOICES_PER_CELL = 20;
const MAX_OPTION_LABEL_CHARS = 200;
/** The most bytes the cards of a sheet hold together, values and bodies as JSON. */
const MAX_CARD_BYTES = 32 * 1024 * 1024;
const OPTION_COLORS: PropertyColor[] = [
  'blue',
  'green',
  'orange',
  'purple',
  'yellow',
  'pink',
  'red',
  'brown',
  'gray',
];

export function inferColumns(grid: Grid): InferredColumn[] {
  const sampled = grid.rows.slice(0, INFERENCE_ROWS);
  const values = grid.headers.map((_, index) =>
    sampled.map((row) => trimWhite(row.cells[index] ?? '')).filter((value) => value !== ''),
  );
  const title = chooseTitleColumn(grid.headers, values);
  return grid.headers.map((header, index) => {
    if (index === title)
      return { index, header, target: 'title', propertyType: 'text', options: [] };
    // Nothing in any row read, past the rows sampled too: no property is made of it.
    const empty = (values[index] ?? []).length === 0;
    if (empty && grid.rows.every((row) => trimWhite(row.cells[index] ?? '') === ''))
      return { index, header, target: 'skip', propertyType: 'text', options: [] };
    const kind = inferColumn(header, values[index] ?? []);
    return {
      index,
      header,
      target: 'newProperty',
      propertyType: kind.propertyType,
      options: kind.options,
    };
  });
}

export function previewOf(grid: Grid, fileName: string): SpreadsheetPreview {
  const width = grid.headers.length;
  return {
    fileName,
    format: grid.format,
    encoding: grid.encoding,
    sheets: grid.sheets,
    selectedSheet: grid.selectedSheet,
    headers: grid.headers,
    sampleRows: grid.rows
      .slice(0, PREVIEW_ROWS)
      .map((row) => Array.from({ length: width }, (_, index) => row.cells[index] ?? '')),
    inferredColumns: inferColumns(grid),
    totalRows: grid.rows.length,
    warnings: grid.warnings,
  };
}

/** A column that sets a property: one of the board's, or a new one. */
export type ImportColumn =
  | { readonly column: number; readonly propertyId: string }
  | { readonly column: number; readonly name: string; readonly propertyType: PropertyType };

export interface Layout {
  readonly title: number | undefined;
  readonly body: number | undefined;
  readonly properties: ImportColumn[];
}

const refuseAt = (index: number, detail: string): never =>
  fail(400, detail, { field: String(index), within: 'columns' });

/** The columns as `asked` maps them (as inferred when it maps none), checked. */
export function layoutOf(
  grid: Grid,
  asked: readonly ColumnMapping[] | undefined,
  board: readonly PropertyTemplate[] | undefined,
): Layout {
  const mappings: readonly ColumnMapping[] = asked?.length
    ? asked
    : inferColumns(grid).map((column) => ({
        column: column.index,
        target: column.target,
        propertyType: column.propertyType,
      }));
  const layout = {
    title: undefined as number | undefined,
    body: undefined as number | undefined,
    properties: [] as ImportColumn[],
  };
  const [columns, properties] = [new Set<number>(), new Set<string>()];
  mappings.forEach((mapping, index) => {
    if (columns.has(mapping.column)) refuseAt(index, 'the column is mapped twice');
    columns.add(mapping.column);
    const header = grid.headers[mapping.column];
    if (header === undefined) refuseAt(index, 'the sheet has no such column');
    switch (mapping.target) {
      case 'skip':
        return;
      case 'title':
        if (layout.title !== undefined) refuseAt(index, "only one column is the cards' titles");
        layout.title = mapping.column;
        return;
      case 'body':
        if (layout.body !== undefined) refuseAt(index, "only one column is the cards' bodies");
        layout.body = mapping.column;
        return;
      case 'property': {
        if (!board) return refuseAt(index, 'a new board has no properties to map a column to');
        const property = board.find((each) => each.id === mapping.propertyId);
        if (!property) return refuseAt(index, 'the board has no property of that `propertyId`');
        if (!isImportableType(property.type))
          refuseAt(index, 'a property of that type takes no values from a spreadsheet');
        if (properties.has(property.id))
          refuseAt(index, 'two columns are mapped to the same property');
        properties.add(property.id);
        layout.properties.push({ column: mapping.column, propertyId: property.id });
        return;
      }
      case 'newProperty': {
        const propertyType = mapping.propertyType ?? 'text';
        if (!isImportableType(propertyType))
          refuseAt(index, 'a property of that type takes no values from a spreadsheet');
        const name = trimWhite(mapping.name ?? '') || header || '';
        layout.properties.push({
          column: mapping.column,
          name: Array.from(name).slice(0, MAX_HEADER_CHARS).join(''),
          propertyType,
        });
      }
    }
  });
  return layout;
}

export interface PlannedCard {
  readonly title: string;
  readonly body: DocNode | null;
  readonly properties: Record<string, unknown>;
}

export interface CardsPlan {
  readonly cardProperties: PropertyTemplate[];
  readonly addedPropertyIds: string[];
  readonly cards: PlannedCard[];
  readonly skippedEmptyRows: number;
  readonly warnings: SpreadsheetWarning[];
}

/**
 * A label as an option is made of it: in NFC, cut to 200 characters, without
 * white space around it after the cut too, so that a label made of a label is
 * itself.
 */
const optionLabel = (label: string): string =>
  trimWhite(
    Array.from(trimWhite(label).normalize('NFC')).slice(0, MAX_OPTION_LABEL_CHARS).join(''),
  );
const optionKey = (label: string): string => optionLabel(label).toLowerCase();

/** The labels a cell names of a property of choices, as many as a cell keeps. */
function labelsOf(type: PropertyType, cell: string): string[] {
  if (type === 'select') return cell === '' ? [] : [optionLabel(cell)];
  if (type !== 'multiSelect') return [];
  return splitChoices(cell).slice(0, MAX_CHOICES_PER_CELL).map(optionLabel);
}

/**
 * Warns of a cell of choices the import does not take whole: one with more
 * choices than a cell keeps, the rest left out, and one with a choice longer
 * than an option's label, cut.
 */
function choiceWarnings(
  type: PropertyType,
  cell: string,
  [row, column]: [number, number],
  warnings: SpreadsheetWarning[],
): void {
  if (type !== 'select' && type !== 'multiSelect') return;
  const choices = type === 'select' ? [cell] : splitChoices(cell);
  const past = choices.length - MAX_CHOICES_PER_CELL;
  if (past > 0)
    warn(
      warnings,
      'valueDropped',
      `${past} choices past the first ${MAX_CHOICES_PER_CELL} were left out`,
      row,
      column,
    );
  const long = choices
    .slice(0, MAX_CHOICES_PER_CELL)
    .some((choice) => Array.from(choice.normalize('NFC')).length > MAX_OPTION_LABEL_CHARS);
  if (long)
    warn(
      warnings,
      'valueCut',
      `a choice was cut to ${MAX_OPTION_LABEL_CHARS} characters`,
      row,
      column,
    );
}

/** The body a row's Markdown makes, read as the server reads it; none for none. */
/** An image or a link that names a file of a board (`fvoci-file://`), in Markdown. */
const FILE_TARGET = /!?\[(?:\\.|[^\]\\])*\]\(\s*fvoci-file:\/\/[^)]*\)/g;

/**
 * The body a row's Markdown makes, if any. An image or a file it names
 * (`fvoci-file://`) is a file of the board the Markdown was written of, which an
 * import brings no file of: it is left out, with a warning.
 */
function bodyOf(
  markdown: string,
  row: number,
  column: number | undefined,
  warnings: SpreadsheetWarning[],
): DocNode | null {
  const kept = markdown.replace(FILE_TARGET, '');
  if (kept !== markdown)
    warn(
      warnings,
      'bodyDropped',
      'the images and files the Markdown names were left out: an import brings no files',
      row,
      column,
    );
  const { content } = markdownToBlocks(kept);
  return content.length === 0 ? null : { type: 'doc', content };
}

function valueOf(property: PropertyTemplate, cell: string, keys: Map<string, string>): unknown {
  switch (property.type) {
    case 'number':
      return parseNumber(cell);
    case 'date': {
      const day = parseDay(cell);
      return day === undefined ? undefined : { from: day };
    }
    case 'checkbox': {
      const checked = parseCheckbox(cell);
      return checked === undefined ? undefined : String(checked);
    }
    case 'url':
      return hasWhite(trimWhite(cell)) || !/[\p{L}\p{N}]/u.test(cell) ? undefined : trimWhite(cell);
    case 'email':
      return isEmailAddress(cell) ? trimWhite(cell) : undefined;
    case 'select':
      return keys.get(optionKey(cell)) ?? null;
    case 'multiSelect': {
      const ids = labelsOf('multiSelect', cell).map((label) => keys.get(optionKey(label)) ?? null);
      return ids.includes(null) ? null : ids.length === 0 ? undefined : [...new Set(ids)];
    }
    default:
      return cell;
  }
}

/**
 * The option of each label of each property (by property id), the labels of the
 * rows the properties of choices lack added to them first where `newId` is
 * given, at most 100 a property, in the colours in turn.
 */
function optionKeysOf(
  properties: readonly PropertyTemplate[],
  rows: readonly (readonly string[])[],
  newId: (() => string) | undefined,
): Map<string, Map<string, string>> {
  const keysOf = new Map<string, Map<string, string>>();
  properties.forEach((property, at) => {
    const keys = new Map(property.options.map((option) => [optionKey(option.label), option.id]));
    keysOf.set(property.id, keys);
    if (!newId || (property.type !== 'select' && property.type !== 'multiSelect')) return;
    let added = 0;
    for (const cells of rows) {
      for (const label of labelsOf(property.type, cells[at] ?? '')) {
        if (label === '' || keys.has(optionKey(label)) || added === MAX_NEW_OPTIONS) continue;
        const option: PropertyOption = {
          id: newId(),
          label,
          color: OPTION_COLORS[property.options.length % OPTION_COLORS.length] ?? 'gray',
        };
        property.options.push(option);
        keys.set(optionKey(label), option.id);
        added += 1;
      }
    }
  });
  return keysOf;
}

/** The properties after the rows, and the cards they make, as the server plans them. */
export function planCards(
  grid: Grid,
  layout: Layout,
  existing: readonly PropertyTemplate[],
  newId: () => string,
  addOptions: boolean,
): CardsPlan {
  const warnings = [...grid.warnings];
  const cardProperties: PropertyTemplate[] = existing.map((property) => ({
    ...property,
    options: [...property.options],
  }));
  const addedPropertyIds: string[] = [];
  const columns = layout.properties.map((column) => {
    if ('propertyId' in column) {
      const property = cardProperties.find((each) => each.id === column.propertyId);
      if (!property) return fail(409, 'the property changed while the sheet was read');
      return { column: column.column, property };
    }
    const property: PropertyTemplate = {
      id: newId(),
      name: column.name,
      type: column.propertyType,
      options: [],
    };
    cardProperties.push(property);
    addedPropertyIds.push(property.id);
    return { column: column.column, property };
  });
  let skippedEmptyRows = grid.skippedEmptyRows;
  const rows = grid.rows.flatMap((row) => {
    const cell = (at: number | undefined): string =>
      at === undefined ? '' : trimWhite(row.cells[at] ?? '');
    const cells = columns.map(({ column }) => cell(column));
    if (
      cell(layout.title) === '' &&
      cell(layout.body) === '' &&
      cells.every((each) => each === '')
    ) {
      skippedEmptyRows += 1;
      return [];
    }
    return [{ row, cells }];
  });
  const keysOf = optionKeysOf(
    columns.map(({ property }) => property),
    rows.map(({ cells }) => cells),
    addOptions ? newId : undefined,
  );
  const encoder = new TextEncoder();
  let held = 0;
  const cards = rows.map(({ row, cells }) => {
    let title = trimWhite(layout.title === undefined ? '' : (row.cells[layout.title] ?? ''));
    if (Array.from(title).length > TITLE_MAX_CHARS) {
      title = Array.from(title).slice(0, TITLE_MAX_CHARS).join('');
      warn(
        warnings,
        'titleCut',
        `the title was cut to ${TITLE_MAX_CHARS} characters`,
        row.number,
        layout.title,
      );
    }
    const properties: Record<string, unknown> = {};
    columns.forEach(({ column, property }, index) => {
      const text = cells[index] ?? '';
      if (text === '') return;
      const value = valueOf(property, text, keysOf.get(property.id) ?? new Map<string, string>());
      if (value === undefined || value === null) {
        const code = value === null ? 'optionLimit' : 'valueDropped';
        warn(
          warnings,
          code,
          `the value does not fit the property "${property.name}"`,
          row.number,
          column,
        );
        return;
      }
      choiceWarnings(property.type, text, [row.number, column], warnings);
      properties[property.id] = value;
    });
    const markdown = layout.body === undefined ? '' : trimWhite(row.cells[layout.body] ?? '');
    const body = markdown === '' ? null : bodyOf(markdown, row.number, layout.body, warnings);
    held += encoder.encode(JSON.stringify({ properties })).byteLength;
    if (body) held += encoder.encode(JSON.stringify(body)).byteLength;
    if (held > MAX_CARD_BYTES) {
      fail(
        422,
        `the cards of the rows up to row ${row.number} hold more than ${MAX_CARD_BYTES} bytes of values and bodies: import fewer rows or columns at a time`,
        { reason: 'spreadsheet_too_large' },
      );
    }
    return { title, body, properties };
  });
  return { cardProperties, addedPropertyIds, cards, skippedEmptyRows, warnings };
}
