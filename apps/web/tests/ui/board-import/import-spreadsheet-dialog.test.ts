/**
 * `ImportSpreadsheetDialog`, in two lifecycles the first review rounds left open:
 * - the preview that adding rows asks for (`boardId`) joins an open board the
 *   reader is no member of first, as every write of theirs does, so that it is
 *   not refused (403) before anything was written; a new board's preview has no
 *   board to join;
 * - what was read, mapped or refused for one board is gone once the dialog shows
 *   another (or closes), so rows read for board A can never be added to board B;
 *   so is the board a finished import made, which is opened as the dialog closes
 *   over the board it was made from and over no other.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import ImportSpreadsheetDialog from '$lib/features/board-import/ImportSpreadsheetDialog.svelte';
import { createBoardView } from '$lib/logic/wire.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';

import { setup, boardOpened } from '../../state/support.ts';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const sheet = (text: string, name = 'tasks.csv'): File =>
  new File([text], name, { type: 'text/csv' });

/** The sheet read and its columns shown, with no refusal (its reader loads on first use, which takes a while). */
async function previewRead(): Promise<void> {
  await waitFor(
    () => {
      expect(screen.queryByRole('status')).toBeNull();
    },
    { timeout: 4000 },
  );
  expect(screen.queryByTestId('import-spreadsheet-error')).toBeNull();
  expect(screen.getByTestId<HTMLButtonElement>('import-spreadsheet-submit').disabled).toBe(false);
}

async function chooseFile(file: File): Promise<void> {
  const input = await screen.findByTestId<HTMLInputElement>('import-spreadsheet-file');
  Object.defineProperty(input, 'files', { value: [file], configurable: true });
  await fireEvent.change(input);
}

/** The seed's first board as an open board of somebody else's, which the reader has not joined. */
async function unjoinedOpenBoard() {
  const made = setup();
  await made.workspace.load();
  const first = made.workspace.sidebar.flatMap((entry) => entry.containers)[0];
  const stored = first && made.world.containers.get(first.id);
  if (!first || !stored) throw new Error('the seed has no board');
  const readerId = (await made.backend.me()).id;
  made.world.containers.set(first.id, { ...stored, visibility: 'open' });
  made.world.members.set(
    first.id,
    (made.world.members.get(first.id) ?? []).filter((member) => member.userId !== readerId),
  );
  const board = await boardOpened(made.workspace, first.id);
  return { made, board, readerId };
}

/** Two boards the reader is a member of: the seed's first, and one they make. */
async function twoBoards() {
  const made = setup();
  await made.workspace.load();
  const first = made.workspace.sidebar.flatMap((entry) => entry.containers)[0];
  if (!first) throw new Error('the seed has no board');
  const { board: other } = await made.backend.createBoard(
    made.world.workspace.id,
    { title: 'Second', visibility: 'private' },
    { title: 'Board', fields: createBoardView().fields },
  );
  // Opening a board parks the one open before it: the first is opened last, to be the one shown.
  const second: BoardStore = await boardOpened(made.workspace, other.id);
  const board = await boardOpened(made.workspace, first.id);
  return { made, first: board, second };
}

describe('the append preview of an open board the reader has not joined', () => {
  it('joins the board before it asks for the preview, instead of being refused', async () => {
    const { made, board, readerId } = await unjoinedOpenBoard();
    expect([board.joinable, board.joinsOnWrite]).toEqual([true, true]);
    const order: string[] = [];
    const join = made.backend.joinContainer.bind(made.backend);
    vi.spyOn(made.backend, 'joinContainer').mockImplementation((id) => {
      order.push('join');
      return join(id);
    });
    const imports = made.backend.spreadsheets;
    const preview = imports.previewSpreadsheet.bind(imports);
    vi.spyOn(imports, 'previewSpreadsheet').mockImplementation((...args) => {
      order.push(args[2]?.boardId ? 'preview:board' : 'preview:new');
      return preview(...args);
    });

    render(ImportSpreadsheetDialog, { props: { open: true, board } });
    await chooseFile(sheet('Title,Status\nOne,Doing\n'));

    await previewRead();
    expect(order).toEqual(['join', 'preview:board']);
    expect(screen.queryByTestId('import-spreadsheet-error')).toBeNull();
    expect(
      (made.world.members.get(board.boardId) ?? []).some((member) => member.userId === readerId),
    ).toBe(true);
  });

  it('does not join for a new board, whose preview has no board', async () => {
    const { made, board } = await unjoinedOpenBoard();
    const join = vi.spyOn(made.backend, 'joinContainer');

    render(ImportSpreadsheetDialog, { props: { open: true, board } });
    await fireEvent.click(await screen.findByTestId('import-spreadsheet-mode-new'));
    await chooseFile(sheet('Title\nOne\n'));

    await previewRead();
    expect(join).not.toHaveBeenCalled();
  });
});

describe('what the dialog read for one board', () => {
  it('is gone once it shows another board, and cannot be imported into it', async () => {
    const { made, first, second } = await twoBoards();
    const added = vi.spyOn(made.backend.spreadsheets, 'importSpreadsheetCards');

    const view = render(ImportSpreadsheetDialog, { props: { open: true, board: first } });
    await chooseFile(sheet('Title,Status\nOne,Doing\n'));
    await previewRead();

    await view.rerender({ open: true, board: second });
    await tick();

    expect(screen.getByTestId<HTMLButtonElement>('import-spreadsheet-submit').disabled).toBe(true);
    expect(screen.queryByTestId('import-spreadsheet-sheet')).toBeNull();
    expect(screen.getByTestId<HTMLInputElement>('import-spreadsheet-file').value).toBe('');
    const form = screen.getByTestId('import-spreadsheet-submit').closest('form');
    if (!form) throw new Error('no form');
    await fireEvent.submit(form);
    await tick();
    expect(added).not.toHaveBeenCalled();
  });

  it('leaves no refusal of one board standing over another', async () => {
    const { made, first, second } = await twoBoards();
    vi.spyOn(made.backend.spreadsheets, 'previewSpreadsheet').mockRejectedValueOnce(
      new Error('unreadable'),
    );

    const view = render(ImportSpreadsheetDialog, { props: { open: true, board: first } });
    await chooseFile(sheet('broken'));
    await screen.findByTestId('import-spreadsheet-error');

    await view.rerender({ open: true, board: second });
    await tick();

    expect(screen.queryByTestId('import-spreadsheet-error')).toBeNull();
  });
});

/** A new board made of a sheet, with a note of what the import changed, so that the dialog stays to say it. */
async function importedWithNotes(
  made: Awaited<ReturnType<typeof twoBoards>>['made'],
  board: BoardStore,
) {
  const imports = made.backend.spreadsheets;
  const real = imports.importSpreadsheetBoard.bind(imports);
  vi.spyOn(imports, 'importSpreadsheetBoard').mockImplementation(async (...args) => ({
    ...(await real(...args)),
    warnings: [{ code: 'titleCut', row: 2, message: 'a title was cut' }],
  }));
  const onOpenBoard = vi.fn<(boardId: string, viewId: string) => void>();
  const view = render(ImportSpreadsheetDialog, { props: { open: true, board, onOpenBoard } });
  await fireEvent.click(await screen.findByTestId('import-spreadsheet-mode-new'));
  await chooseFile(sheet('Title\nOne\n', 'notes.csv'));
  await previewRead();
  await fireEvent.click(screen.getByTestId('import-spreadsheet-submit'));
  await screen.findByTestId('import-spreadsheet-result');
  return { view, onOpenBoard };
}

const dismiss = async (): Promise<void> => {
  await fireEvent.keyDown(document.body, { key: 'Escape', code: 'Escape' });
  await tick();
};

describe('the board a finished import made', () => {
  it('is opened as the dialog closes over the board it was made from, once', async () => {
    const { made, first } = await twoBoards();
    const { onOpenBoard } = await importedWithNotes(made, first);
    await dismiss();
    expect(onOpenBoard).toHaveBeenCalledTimes(1);
    expect(onOpenBoard.mock.calls[0]?.[0]).not.toBe(first.boardId);
  });

  it('is not opened by closing the dialog once it shows another board', async () => {
    const { made, first, second } = await twoBoards();
    const { view, onOpenBoard } = await importedWithNotes(made, first);

    await view.rerender({ open: true, board: second, onOpenBoard });
    await tick();
    expect(screen.getByTestId('import-spreadsheet-submit')).toBeTruthy();
    await dismiss();

    expect(onOpenBoard).not.toHaveBeenCalled();
  });

  it('is not opened either on coming back to the board it was made from: the dialog is clean there', async () => {
    const { made, first, second } = await twoBoards();
    const { view, onOpenBoard } = await importedWithNotes(made, first);

    await view.rerender({ open: true, board: second, onOpenBoard });
    await tick();
    await view.rerender({ open: true, board: first, onOpenBoard });
    await tick();
    expect(screen.queryByTestId('import-spreadsheet-result')).toBeNull();
    await dismiss();

    expect(onOpenBoard).not.toHaveBeenCalled();
  });
});
