/**
 * A spreadsheet read into boards by the real server: a CP949 CSV's rows added
 * to a board, its "Status" filled from the column of that name and a new
 * number property made, taken back whole by one ⌘Z (Ctrl+Z) and brought back
 * by redo; and a workbook made a new board, opened at its table, with a kanban
 * by its first select.
 */
import { expect, test, type APIRequestContext } from '@playwright/test';

import { ON_A_VIEW } from '../e2e/address.ts';
import { primaryKey } from '../e2e/keyboard.support.ts';
import { sidebar } from '../e2e/shell.support.ts';
import { cell, serial1900, workbook } from '../tests/support/viewer-xlsx.ts';

import {
  boardPath,
  makeBoard,
  person,
  placeOf,
  putAwayWelcomeBoard,
  register,
  type Schemas,
  signedIn,
  signInOnPage,
  watchErrors,
} from './support.ts';

test.use({ locale: 'en-US' });

async function cardTitles(
  api: APIRequestContext,
  { workspaceId, boardId }: { workspaceId: string; boardId: string },
): Promise<string[]> {
  const answer = await api.get(`/api/v1/w/${workspaceId}/boards/${boardId}/cards?perPage=200`);
  expect(answer.ok()).toBe(true);
  return ((await answer.json()) as Schemas['Block'][]).map((card) => card.title);
}

/** "제목,Status,Points" and two rows, as Excel in Korean saves a CSV (CP949). */
const KOREAN_CSV = Buffer.from(
  'c1a6b8f12c5374617475732c506f696e74730ab1e2c8b920c8b8c0c72c446f6e652c330abfb9bbea20b0cbc5e42c4e6f7420737461727465642c350a',
  'hex',
);

test('rows of a CP949 CSV are added to a board as one step, and a workbook makes a board', async ({
  page,
  baseURL,
}) => {
  const base = baseURL ?? '';
  const owner = person('sheets');
  await register(base, owner);
  const api = await signedIn(base, owner);
  await putAwayWelcomeBoard(api);
  const errors = watchErrors(page);
  await page.goto('/');
  await signInOnPage(page, owner);

  // A private board with no cards: "Status" (To do, Doing, Done), "Note" and "Due". It is
  // private so that its "#2" is nobody else's to find: the people of these tests share a
  // workspace, and an open board's cards are found by every member of it.
  const place = await makeBoard(api, { title: 'Sheets', cards: [] });
  await page.goto(boardPath(place, place.viewId));
  await expect(page.getByTestId('view-header')).toBeVisible();
  expect(await cardTitles(api, place)).toEqual([]);

  await page.getByTestId('view-header').locator('[data-tool="more"]').click();
  await page.getByRole('menuitem', { name: 'Import spreadsheet…' }).click();
  const dialog = page.getByTestId('import-spreadsheet-dialog');
  await dialog.getByTestId('import-spreadsheet-file').setInputFiles({
    name: '할 일.csv',
    mimeType: 'text/csv',
    buffer: KOREAN_CSV,
  });
  await expect(dialog.getByTestId('import-spreadsheet-total')).toHaveText('Rows to import: 2');
  await expect(dialog.getByTestId('import-spreadsheet-preview')).toContainText('기획 회의');
  await expect(dialog.getByTestId('import-spreadsheet-column-0')).toHaveValue('title');
  // "Status" is the board's own; "Points" becomes a number.
  await expect(dialog.getByTestId('import-spreadsheet-column-1')).toHaveValue(/^property:/);
  await expect(dialog.getByTestId('import-spreadsheet-type-2')).toHaveValue('number');
  const imported = page.waitForResponse(
    (answer) =>
      answer.request().method() === 'POST' &&
      answer.url().endsWith(`/boards/${place.boardId}/import-spreadsheet`),
  );
  await dialog.getByTestId('import-spreadsheet-submit').click();
  expect((await imported).status()).toBe(201);
  await expect(dialog).toHaveCount(0);
  await expect.poll(() => cardTitles(api, place)).toHaveLength(2);
  expect((await cardTitles(api, place)).sort()).toEqual(['기획 회의', '예산 검토']);
  const board = (await (
    await api.get(`/api/v1/w/${place.workspaceId}/containers/${place.boardId}`)
  ).json()) as Schemas['Container'];
  const status = board.cardProperties.find((property) => property.name === 'Status');
  expect(status?.options.map((option) => option.label)).toEqual(
    expect.arrayContaining(['Done', 'Not started']),
  );
  expect(board.cardProperties.find((property) => property.name === 'Points')?.type).toBe('number');
  // The cards are on the page too, as they came over the socket and the board was read again.
  await expect(page.getByText('기획 회의', { exact: true }).first()).toBeVisible();

  // One undo takes every card back; redo brings them all.
  await page.keyboard.press(await primaryKey(page, 'z'));
  await expect.poll(() => cardTitles(api, place)).toEqual([]);
  await expect(page.getByText('기획 회의', { exact: true })).toHaveCount(0);
  await page.keyboard.press(await primaryKey(page, 'Shift+z'));
  await expect
    .poll(async () => (await cardTitles(api, place)).sort())
    .toEqual(['기획 회의', '예산 검토']);

  // A workbook made a new board, opened at its table.
  await page.getByTestId('view-header').locator('[data-tool="more"]').click();
  await page.getByRole('menuitem', { name: 'Import spreadsheet…' }).click();
  await dialog.getByText('Create a new board', { exact: true }).click();
  const rows = [
    `<row r="1">${cell('A1', 0, 's')}${cell('B1', 1, 's')}${cell('C1', 2, 's')}</row>`,
    `<row r="2">${cell('A2', 3, 's')}${cell('B2', serial1900(2026, 4, 1), undefined, 1)}${cell('C2', 5, 's')}</row>`,
    `<row r="3">${cell('A3', 4, 's')}${cell('B3', serial1900(2026, 4, 2), undefined, 1)}${cell('C3', 5, 's')}</row>`,
    `<row r="4">${cell('A4', 6, 's')}${cell('B4', serial1900(2026, 4, 3), undefined, 1)}${cell('C4', 7, 's')}</row>`,
  ].join('');
  await dialog.getByTestId('import-spreadsheet-file').setInputFiles({
    name: 'Launch plan.xlsx',
    mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
    buffer: workbook({
      sheets: [{ name: 'Plan', xml: `<sheetData>${rows}</sheetData>` }],
      strings: ['Task', 'Due', 'Stage', 'Brief', 'Design', 'Doing', 'Build', 'Todo'],
      stylesXml: '<cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs>',
    }),
  });
  await expect(dialog.getByTestId('import-spreadsheet-board-title')).toHaveValue('Launch plan');
  await expect(dialog.getByTestId('import-spreadsheet-type-1')).toHaveValue('date');
  await expect(dialog.getByTestId('import-spreadsheet-type-2')).toHaveValue('select');
  await dialog.getByTestId('import-spreadsheet-submit').click();
  await expect(dialog).toHaveCount(0);
  await expect(page).toHaveURL(ON_A_VIEW);
  const made2 = placeOf(page.url());
  expect(made2.boardId).not.toBe(place.boardId);
  expect((await cardTitles(api, made2)).sort()).toEqual(['Brief', 'Build', 'Design']);
  const views = (await (
    await api.get(`/api/v1/w/${made2.workspaceId}/boards/${made2.boardId}/views`)
  ).json()) as Schemas['Block'][];
  expect(views.map((view) => [view.title, view.fields.viewType])).toEqual([
    ['Table', 'table'],
    ['Board', 'board'],
  ]);
  expect(views[0]?.id).toBe(made2.viewId);
  await expect(sidebar(page).getByText('Launch plan', { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});
