/**
 * A spreadsheet read into a board, for the screens: its preview, a new board
 * of it filed in the sidebar at once, and its rows added to the open board
 * as one step of the history. Undoing that step deletes the cards it made
 * (`batchDeleteCards`, 200 at a time); redoing it brings them back
 * (`batchRestoreCards`). Either goes on past a card somebody else deleted,
 * restored or moved meanwhile, and either may be tried again after it
 * stopped halfway. The properties and options it added stay: they are the
 * board's, and other cards may use them by then.
 */
import type { BoardStore } from './board.svelte.ts';
import { sendInBatches } from './card-batches.ts';
import type {
  SpreadsheetBoardImported,
  SpreadsheetCardsImported,
  SpreadsheetImportOptions,
  SpreadsheetImports,
  SpreadsheetPreview,
} from './spreadsheet-import-types.ts';
import type { Workspace } from './workspace.svelte.ts';

/** The spreadsheet imports of the backend; one that has none (a public link) refuses as the server would. */
function importsOf(workspace: Workspace): SpreadsheetImports {
  const imports = workspace.backend.spreadsheets;
  if (!imports) throw new Error('spreadsheet imports are not offered here');
  return imports;
}

export function previewSpreadsheet(
  workspace: Workspace,
  file: File,
  request: { readonly sheet?: string; readonly boardId?: string } = {},
): Promise<SpreadsheetPreview> {
  const workspaceId = workspace.info?.id;
  if (!workspaceId) return Promise.reject(new Error('no workspace is open'));
  return importsOf(workspace).previewSpreadsheet(workspaceId, file, request);
}

/** Makes a board of the sheet and files it in the sidebar; the caller opens it. */
export async function importSpreadsheetBoard(
  workspace: Workspace,
  file: File,
  options: SpreadsheetImportOptions,
): Promise<SpreadsheetBoardImported> {
  const workspaceId = workspace.info?.id;
  if (!workspaceId) throw new Error('no workspace is open');
  const made = await importsOf(workspace).importSpreadsheetBoard(workspaceId, file, options);
  workspace.receiveContainer(made.board);
  return made;
}

/**
 * Adds the sheet's rows to the board as one step of the history, and reads
 * the board again for its cards and properties. Rejects, and leaves no step,
 * when the server refuses the rows.
 */
export async function importSpreadsheetCards(
  board: BoardStore,
  file: File,
  options: SpreadsheetImportOptions,
): Promise<SpreadsheetCardsImported> {
  const backend = board.workspace.backend;
  const imports = importsOf(board.workspace);
  let made: SpreadsheetCardsImported | undefined;
  await board.workspace.undo.perform(
    () =>
      board.writeJoined(async () => {
        if (!made) {
          made = await imports.importSpreadsheetCards(board.boardId, file, options);
          board.workspace.receiveContainer(made.board);
          await board.refresh();
          return made.createdCardIds;
        }
        const passedOver = await sendInBatches(made.createdCardIds, async (batch) => {
          board.receiveCards(await backend.batchRestoreCards(board.boardId, batch));
        });
        // A card passed over is back already (an earlier try brought it) or
        // gone for good: the board, read again, says which.
        if (passedOver) await board.refresh();
        return made.createdCardIds;
      }),
    async (cardIds) => {
      for (const id of cardIds) board.deleting(id);
      // A card passed over is deleted already or on another board: gone from this one all the same.
      await sendInBatches(cardIds, (batch) => backend.batchDeleteCards(board.boardId, batch));
      const gone = new Set(cardIds);
      board.cards = board.cards.filter((card) => !gone.has(card.id));
      if (board.openCard && gone.has(board.openCard.cardId)) board.closeCard();
    },
    'importSpreadsheet',
  );
  if (!made) throw new Error('the import made nothing');
  return made;
}
