/**
 * A spreadsheet read into a board through the screens' state, over the
 * in-memory backend: the dialog's first mapping of the columns, rows added to
 * the open board as one step of the history (undone and redone whole), and a
 * new board of a sheet filed in the sidebar.
 */
import { describe, expect, it, vi } from 'vitest';

import {
  fileStemOf,
  initialRows,
  mappingsOf,
  rowsForMode,
  rowsProblem,
} from '$lib/features/board-import/spreadsheet-mapping.ts';
import { BackendError } from '$lib/state/backend.ts';
import {
  importSpreadsheetBoard,
  importSpreadsheetCards,
  previewSpreadsheet,
} from '$lib/state/spreadsheet-import.ts';

import { openFirstBoard, settle, STATUS, boardOpened } from './support.ts';

const csv = (text: string, name = 'tasks.csv'): File =>
  new File([text], name, { type: 'text/csv' });

describe('the columns as the dialog first maps them', () => {
  it('fills a property of the same name when adding, and makes new ones for a new board', async () => {
    const { board, workspace } = await openFirstBoard();
    const file = csv('Title,status,Note\nOne,Doing,x\nTwo,Blocked,y\nThree,Doing,z\n');
    const preview = await previewSpreadsheet(workspace, file, { boardId: board.boardId });
    const properties = board.board?.cardProperties ?? [];
    const rows = initialRows(preview, properties, 'append');
    expect(rows.map((row) => row.choice)).toEqual(['title', `property:${STATUS}`, 'new']);
    expect(rowsProblem(rows)).toBeUndefined();
    expect(mappingsOf(rows)).toEqual([
      { column: 0, target: 'title' },
      { column: 1, target: 'property', propertyId: STATUS },
      { column: 2, target: 'newProperty', propertyType: 'text', name: 'Note' },
    ]);
    const fresh = rowsForMode(rows, preview, properties, 'new');
    expect(fresh.map((row) => row.choice)).toEqual(['title', 'new', 'new']);
    expect(fresh[1]?.type).toBe('select');
    expect(rowsProblem(fresh.map((row) => ({ ...row, choice: 'title' })))).toBeTruthy();
    expect(fileStemOf('C:\\data\\업무 목록.xlsx')).toBe('업무 목록');
  });
});

describe('importSpreadsheetCards', () => {
  it('adds the rows as one step of the history, undone and redone whole', async () => {
    const { board, workspace } = await openFirstBoard();
    const before = board.cards.length;
    const file = csv('Title,Status\nOne,Doing\nTwo,Blocked\n');
    const added = await importSpreadsheetCards(board, file, {
      columns: [
        { column: 0, target: 'title' },
        { column: 1, target: 'property', propertyId: STATUS },
      ],
    });
    await settle();
    expect(added.importedCount).toBe(2);
    expect(board.cards.map((card) => card.title)).toEqual(expect.arrayContaining(['One', 'Two']));
    const status = board.board?.cardProperties.find((property) => property.id === STATUS);
    expect(status?.options.map((option) => option.label)).toContain('Blocked');
    expect(workspace.undo.canUndo).toBe(true);

    await workspace.undo.undo();
    await settle();
    expect(board.cards).toHaveLength(before);
    expect(board.cards.some((card) => added.createdCardIds.includes(card.id))).toBe(false);
    // The option the rows added stays: it is the board's now.
    expect(
      board.board?.cardProperties
        .find((property) => property.id === STATUS)
        ?.options.map((option) => option.label),
    ).toContain('Blocked');

    await workspace.undo.redo();
    await settle();
    expect(board.cards).toHaveLength(before + 2);
    expect(board.cards.filter((card) => added.createdCardIds.includes(card.id))).toHaveLength(2);
  });

  it('undoes past a card another member deleted, and deletes the rest', async () => {
    const { board, backend, other, workspace } = await openFirstBoard();
    const before = (await backend.cards(board.boardId)).length;
    const added = await importSpreadsheetCards(board, csv('Title\nOne\nTwo\nThree\n'), {
      columns: [{ column: 0, target: 'title' }],
    });
    await settle();
    const [first] = added.createdCardIds;
    if (!first) throw new Error('no card was made');
    await other.batchDeleteCards(board.boardId, [first]);
    await settle();

    // As the server: a batch naming a card that is no longer on the board is refused whole.
    const remove = backend.batchDeleteCards.bind(backend);
    const sent: number[] = [];
    const spy = vi
      .spyOn(backend, 'batchDeleteCards')
      .mockImplementation((boardId: string, ids: readonly string[]) => {
        sent.push(ids.length);
        return ids.includes(first)
          ? Promise.reject(new BackendError(404, { detail: 'no such card' }))
          : remove(boardId, ids);
      });
    await workspace.undo.undo();
    await settle();
    spy.mockRestore();
    // The batch of three is refused for the one gone; the others go a card at a time.
    expect(sent).toEqual([3, 1, 1, 1]);
    expect(await backend.cards(board.boardId)).toHaveLength(before);
    expect(board.cards.some((card) => added.createdCardIds.includes(card.id))).toBe(false);
  });

  it('redoes again after a redo that stopped halfway, past the batch it brought back', async () => {
    const { board, backend, workspace } = await openFirstBoard();
    const before = (await backend.cards(board.boardId)).length;
    const rows = Array.from({ length: 201 }, (_, at) => `Row ${String(at + 1)}`);
    const added = await importSpreadsheetCards(board, csv(`Title\n${rows.join('\n')}\n`), {
      columns: [{ column: 0, target: 'title' }],
    });
    expect(added.createdCardIds).toHaveLength(201);
    await workspace.undo.undo();
    await settle();
    expect(await backend.cards(board.boardId)).toHaveLength(before);

    // The first batch of 200 comes back; the answer to the second is lost.
    const restore = backend.batchRestoreCards.bind(backend);
    let calls = 0;
    const spy = vi
      .spyOn(backend, 'batchRestoreCards')
      .mockImplementation((boardId: string, ids: readonly string[]) => {
        calls += 1;
        return calls === 2
          ? Promise.reject(new BackendError(0, { detail: 'no answer' }))
          : restore(boardId, ids);
      });
    await expect(workspace.undo.redo()).rejects.toMatchObject({ status: 0 });
    expect(await backend.cards(board.boardId)).toHaveLength(before + 200);

    await workspace.undo.redo();
    await settle();
    spy.mockRestore();
    expect(await backend.cards(board.boardId)).toHaveLength(before + 201);
    expect(board.cards.filter((card) => added.createdCardIds.includes(card.id))).toHaveLength(201);
    expect(workspace.undo.canUndo).toBe(true);
  });

  it('leaves no step when the rows are refused', async () => {
    const { board, workspace } = await openFirstBoard();
    await expect(
      importSpreadsheetCards(board, csv('Title\nOne\n'), {
        columns: [{ column: 3, target: 'title' }],
      }),
    ).rejects.toMatchObject({ status: 400 });
    expect(workspace.undo.canUndo).toBe(false);
  });
});

describe('the memory backend, as the server', () => {
  it('previews for no board of another workspace', async () => {
    const { backend, board, world } = await openFirstBoard();
    const own = await backend.spreadsheets.previewSpreadsheet(world.workspace.id, csv('T\nA\n'), {
      boardId: board.boardId,
    });
    expect(own.totalRows).toBe(1);
    const other = [...world.containers.values()].find(
      (each) => each.workspaceId !== world.workspace.id,
    )?.workspaceId;
    const elsewhere = other ?? 'no-such-workspace';
    await expect(
      backend.spreadsheets.previewSpreadsheet(elsewhere, csv('T\nA\n'), { boardId: board.boardId }),
    ).rejects.toMatchObject({ status: 404 });
  });

  it('adds no cards to a board deleted while the file was read', async () => {
    const { backend, board, world } = await openFirstBoard();
    let release: (bytes: ArrayBuffer) => void = () => undefined;
    const slow = {
      name: 'slow.csv',
      arrayBuffer: () =>
        new Promise<ArrayBuffer>((resolve) => {
          release = resolve;
        }),
    } as unknown as File;
    const importing = backend.spreadsheets.importSpreadsheetCards(board.boardId, slow);
    await settle();
    await backend.deleteContainer(board.boardId);
    release(new TextEncoder().encode('Title\nOne\n').buffer);
    await expect(importing).rejects.toMatchObject({ status: 404 });
    const made = [...world.blocks.values()].filter((block) => block.title === 'One');
    expect(made).toEqual([]);
  });

  it('leaves out the files a body names, with a warning', async () => {
    const { backend, world } = await openFirstBoard();
    const made = await backend.spreadsheets.importSpreadsheetBoard(
      world.workspace.id,
      csv(
        'Task,Note\nA,see ![moon](fvoci-file://moon.png) and [r](fvoci-file://r.pdf)\nB,![only](fvoci-file://only.png)\n',
      ),
      {
        columns: [
          { column: 0, target: 'title' },
          { column: 1, target: 'body' },
        ],
      },
    );
    expect(made.importedCount).toBe(2);
    const dropped = made.warnings.filter((warning) => warning.code === 'bodyDropped');
    expect(dropped.map((warning) => warning.row)).toEqual([2, 3]);
    const cards = made.createdCardIds.map((id) => world.blocks.get(id));
    expect(JSON.stringify(cards[0]?.body)).toContain('see');
    expect(JSON.stringify(cards[0]?.body)).not.toContain('fvoci-file');
    expect(cards[1]?.body ?? null).toBeNull();
  });

  it('refuses rows whose cards hold more than 32 MiB together', async () => {
    const { backend, world } = await openFirstBoard();
    // 63 columns of 20 two-letter choices each, of 100 labels: some 50,000 bytes a card.
    const columns = Array.from({ length: 63 }, (_, at) => at);
    const lines = Array.from({ length: 700 }, (_, row) =>
      columns
        .map(() =>
          Array.from({ length: 20 }, (_, choice) =>
            String((row + choice) % 100).padStart(2, '0'),
          ).join(';'),
        )
        .join(','),
    );
    const text = [columns.map((at) => `Tags ${at}`).join(','), ...lines].join('\n');
    const before = world.containers.size;
    await expect(
      backend.spreadsheets.importSpreadsheetBoard(world.workspace.id, csv(text), {
        columns: columns.map((column) => ({
          column,
          target: 'newProperty' as const,
          propertyType: 'multiSelect' as const,
          name: `Tags ${column}`,
        })),
      }),
    ).rejects.toMatchObject({ status: 422, reason: 'spreadsheet_too_large' });
    expect(world.containers.size).toBe(before);
  });
});

describe('importSpreadsheetBoard', () => {
  it('makes a board of a table and a kanban by its first select, filed in the sidebar', async () => {
    const { workspace } = await openFirstBoard();
    const made = await importSpreadsheetBoard(
      workspace,
      csv('Task,Stage\nOne,Todo\nTwo,Done\nThree,Todo\n', 'plan.csv'),
      { boardTitle: '계획' },
    );
    expect(made.importedCount).toBe(3);
    expect(made.board.title).toBe('계획');
    const filed = workspace.sidebar.flatMap((entry) => entry.containers);
    expect(filed.map((container) => container.id)).toContain(made.boardId);
    const opened = await boardOpened(workspace, made.boardId);
    expect(opened.views.map((view) => view.fields.viewType)).toEqual(['table', 'board']);
    expect(opened.views[0]?.id).toBe(made.viewId);
    expect(opened.cards.map((card) => card.title).sort()).toEqual(['One', 'Three', 'Two']);
  });
});
