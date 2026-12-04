/**
 * Spreadsheets read as the cards of a board on the server
 * (`previewSpreadsheet`, `importSpreadsheetBoard`, `importSpreadsheetCards`):
 * the file and its options go as one multipart form.
 */
import type { Container } from '../logic/wire.ts';
import type {
  SpreadsheetBoardImported,
  SpreadsheetCardsImported,
  SpreadsheetImportOptions,
  SpreadsheetImports,
  SpreadsheetPreview,
} from '../state/spreadsheet-import-types.ts';

import { containerOf, type Schemas } from './convert.ts';
import type { RequestOptions } from './http.ts';
import type { WorkspacePath } from './requests.ts';

/** A request under `workspaceId`, or under the workspace of the board `params.boardId` names. */
type Ask = <T>(
  path: WorkspacePath,
  params: Record<string, string>,
  options?: RequestOptions,
  workspaceId?: string,
) => Promise<T>;

/** The form of a file and, where they say something, its options. */
function formOf(file: File, options: SpreadsheetImportOptions | undefined): FormData {
  const form = new FormData();
  form.set('file', file, file.name);
  const wire: Schemas['SpreadsheetImportOptions'] = {
    ...(options?.sheet ? { sheet: options.sheet } : {}),
    ...(options?.boardTitle?.trim() ? { boardTitle: options.boardTitle.trim() } : {}),
    ...(options?.columns?.length
      ? { columns: options.columns.map((column) => ({ ...column })) }
      : {}),
  };
  if (Object.keys(wire).length > 0) form.set('options', JSON.stringify(wire));
  return form;
}

export class ServerSpreadsheetImports implements SpreadsheetImports {
  readonly #ask: Ask;
  readonly #learn: (containers: readonly Schemas['Container'][]) => void;

  constructor(ask: Ask, learn: (containers: readonly Schemas['Container'][]) => void) {
    this.#ask = ask;
    this.#learn = learn;
  }

  previewSpreadsheet(
    workspaceId: string,
    file: File,
    request: { readonly sheet?: string; readonly boardId?: string } = {},
  ): Promise<SpreadsheetPreview> {
    const form = new FormData();
    form.set('file', file, file.name);
    if (request.sheet) form.set('sheet', request.sheet);
    if (request.boardId) form.set('boardId', request.boardId);
    return this.#ask<Schemas['SpreadsheetPreview']>(
      '/boards/preview-spreadsheet',
      {},
      { method: 'POST', form },
      workspaceId,
    );
  }

  async importSpreadsheetBoard(
    workspaceId: string,
    file: File,
    options?: SpreadsheetImportOptions,
  ): Promise<SpreadsheetBoardImported> {
    const made = await this.#ask<Schemas['SpreadsheetBoardImported']>(
      '/boards/import-spreadsheet',
      {},
      { method: 'POST', form: formOf(file, options) },
      workspaceId,
    );
    this.#learn([made.board]);
    return { ...made, board: containerOf(made.board) };
  }

  async importSpreadsheetCards(
    boardId: string,
    file: File,
    options?: SpreadsheetImportOptions,
  ): Promise<SpreadsheetCardsImported> {
    const added = await this.#ask<Schemas['SpreadsheetCardsImported']>(
      '/boards/{boardId}/import-spreadsheet',
      { boardId },
      { method: 'POST', form: formOf(file, options) },
    );
    const board: Container = containerOf(added.board);
    return { ...added, board };
  }
}
