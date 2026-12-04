/**
 * A spreadsheet read into a board in the in-memory world (Chromium and
 * WebKit): a CSV's rows added to the open board from its "…", taken back
 * whole by one ⌘Z (Ctrl+Z); a workbook's second sheet made a new board,
 * opened at its table, at 390px with nothing wider than the screen; a sheet
 * that cannot be read leaving the one read before; a CSV in CP949 read as
 * Korean.
 */
import { expect, test, type Page } from '@playwright/test';

import { cell, serial1900, workbook } from '../tests/support/viewer-xlsx.ts';

import { primaryKey } from './keyboard.support.ts';
import { FIRST_BOARD, openApp, topBar } from './shell.support.ts';

interface Dev {
  backend: {
    workspaces: () => Promise<{ id: string }[]>;
    boards: (workspaceId: string) => Promise<{ id: string; title: string }[]>;
    cards: (boardId: string) => Promise<{ title: string }[]>;
    container: (boardId: string) => Promise<{ cardProperties: { name: string; type: string }[] }>;
  };
}

/** The titles of the cards of the board called `title`, as the backend has them. */
function cardTitles(page: Page, title: string): Promise<string[]> {
  return page.evaluate(async (wanted) => {
    const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
    const [workspace] = await backend.workspaces();
    if (!workspace) throw new Error('no workspace');
    const board = (await backend.boards(workspace.id)).find((each) => each.title === wanted);
    if (!board) return [];
    return (await backend.cards(board.id)).map((card) => card.title);
  }, title);
}

/** The names and types of the card properties of the board called `title`. */
function propertiesOf(page: Page, title: string): Promise<string[]> {
  return page.evaluate(async (wanted) => {
    const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
    const [workspace] = await backend.workspaces();
    if (!workspace) throw new Error('no workspace');
    const board = (await backend.boards(workspace.id)).find((each) => each.title === wanted);
    if (!board) return [];
    const { cardProperties } = await backend.container(board.id);
    return cardProperties.map((property) => `${property.name}:${property.type}`);
  }, title);
}

async function openImport(page: Page): Promise<void> {
  await page.getByTestId('view-header').locator('[data-tool="more"]').click();
  await page.getByRole('menuitem', { name: 'Import spreadsheet…' }).click();
  await expect(page.getByTestId('import-spreadsheet-dialog')).toBeVisible();
}

test('rows of a CSV are added to the board, and one undo takes them all back', async ({ page }) => {
  await openApp(page);
  const before = await cardTitles(page, FIRST_BOARD);
  await openImport(page);
  const dialog = page.getByTestId('import-spreadsheet-dialog');
  await expect(dialog.getByTestId('import-spreadsheet-mode-append')).toBeChecked();
  await dialog.getByTestId('import-spreadsheet-file').setInputFiles({
    name: 'more.csv',
    mimeType: 'text/csv',
    buffer: Buffer.from('\uFEFFTitle,Points,Note\nFrom a sheet,3,first\nAnd another,5,second\n'),
  });
  await expect(dialog.getByTestId('import-spreadsheet-total')).toHaveText('Rows to import: 2');
  await expect(dialog.getByTestId('import-spreadsheet-preview').locator('tbody tr')).toHaveCount(2);
  await expect(dialog.getByTestId('import-spreadsheet-column-0')).toHaveValue('title');
  await expect(dialog.getByTestId('import-spreadsheet-type-1')).toHaveValue('number');
  await expect(dialog.getByTestId('import-spreadsheet-name-1')).toHaveValue('Points');
  // The points become a text property named "Score"; the note is not wanted.
  await dialog.getByTestId('import-spreadsheet-type-1').selectOption('text');
  await dialog.getByTestId('import-spreadsheet-name-1').fill('Score');
  await dialog.getByTestId('import-spreadsheet-column-2').selectOption('skip');
  await dialog.getByTestId('import-spreadsheet-submit').click();
  await expect(dialog).toHaveCount(0);
  await expect
    .poll(() => cardTitles(page, FIRST_BOARD))
    .toEqual(expect.arrayContaining([...before, 'From a sheet', 'And another']));
  await expect(topBar(page).getByTestId('undo')).toBeEnabled();
  const properties = await propertiesOf(page, FIRST_BOARD);
  expect(properties).toContain('Score:text');
  expect(properties.filter((property) => property.startsWith('Points:'))).toEqual([]);
  expect(properties.filter((property) => property.startsWith('Note:'))).toEqual([]);

  await page.keyboard.press(await primaryKey(page, 'z'));
  await expect.poll(async () => (await cardTitles(page, FIRST_BOARD)).length).toBe(before.length);
  expect(await cardTitles(page, FIRST_BOARD)).not.toContain('From a sheet');

  await page.keyboard.press(await primaryKey(page, 'Shift+z'));
  await expect
    .poll(async () => (await cardTitles(page, FIRST_BOARD)).length)
    .toBe(before.length + 2);
});

test('a sheet of a workbook makes a new board, opened at its table, on a phone', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openApp(page);
  const second = [
    `<row r="1">${cell('A1', 0, 's')}${cell('B1', 1, 's')}${cell('C1', 2, 's')}</row>`,
    `<row r="2">${cell('A2', 3, 's')}${cell('B2', serial1900(2026, 4, 1), undefined, 1)}${cell('C2', 5, 's')}</row>`,
    `<row r="3">${cell('A3', 4, 's')}${cell('B3', serial1900(2026, 4, 2), undefined, 1)}${cell('C3', 6, 's')}</row>`,
    `<row r="4">${cell('A4', 7, 's')}${cell('B4', serial1900(2026, 4, 3), undefined, 1)}${cell('C4', 5, 's')}</row>`,
  ].join('');
  const file = workbook({
    sheets: [
      {
        name: 'Notes',
        xml: `<sheetData><row r="1">${cell('A1', 8, 's')}</row><row r="2">${cell('A2', 9, 's')}</row></sheetData>`,
      },
      { name: '일정', xml: `<sheetData>${second}</sheetData>` },
    ],
    strings: [
      '제목',
      '마감',
      '상태',
      '기획',
      '디자인',
      '진행 중',
      '완료',
      '개발',
      'Memo',
      'just one',
    ],
    stylesXml: '<cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs>',
  });
  await openImport(page);
  const dialog = page.getByTestId('import-spreadsheet-dialog');
  await dialog.getByText('Create a new board', { exact: true }).click();
  await expect(dialog.getByTestId('import-spreadsheet-mode-new')).toBeChecked();
  await dialog.getByTestId('import-spreadsheet-file').setInputFiles({
    name: '분기 계획.xlsx',
    mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
    buffer: file,
  });
  await expect(dialog.getByTestId('import-spreadsheet-board-title')).toHaveValue('분기 계획');
  await expect(dialog.getByTestId('import-spreadsheet-total')).toHaveText('Rows to import: 1');
  // Another sheet reads the file again.
  await dialog.getByTestId('import-spreadsheet-sheet').selectOption('일정');
  await expect(dialog.getByTestId('import-spreadsheet-total')).toHaveText('Rows to import: 3');
  await expect(dialog.getByTestId('import-spreadsheet-type-1')).toHaveValue('date');
  await expect(dialog.getByTestId('import-spreadsheet-type-2')).toHaveValue('select');
  await expect(dialog.getByTestId('import-spreadsheet-preview')).toContainText('2026-04-01');

  // Nothing of the dialog is wider than the phone; its fields are 16px, so no zoom on focus.
  const fit = await dialog.evaluate((element) => ({
    scroll: element.scrollWidth - element.clientWidth,
    right: element.getBoundingClientRect().right,
    font: getComputedStyle(
      element.querySelector('[data-testid="import-spreadsheet-board-title"]') ?? element,
    ).fontSize,
  }));
  expect(fit.scroll).toBe(0);
  expect(fit.right).toBeLessThanOrEqual(390);
  expect(fit.font).toBe('16px');

  await dialog.getByTestId('import-spreadsheet-submit').click();
  await expect(dialog).toHaveCount(0);
  await expect(topBar(page).getByTestId('board-title')).toHaveValue('분기 계획');
  await expect
    .poll(() => cardTitles(page, '분기 계획'))
    .toEqual(expect.arrayContaining(['기획', '디자인', '개발']));
  await expect(page.getByTestId('view-header')).toContainText('Table');
});

test('what the import left out is told before the dialog closes, and the new board then opens', async ({
  page,
}) => {
  await openApp(page);
  await openImport(page);
  const dialog = page.getByTestId('import-spreadsheet-dialog');
  await dialog.getByText('Create a new board', { exact: true }).click();
  await dialog.getByTestId('import-spreadsheet-file').setInputFiles({
    name: 'Estimates.csv',
    mimeType: 'text/csv',
    buffer: Buffer.from('Task,Points\nDraw,3\nBuild,lots\n'),
  });
  await expect(dialog.getByTestId('import-spreadsheet-total')).toHaveText('Rows to import: 2');
  // "lots" is no number: the column is read as text, and made a number all the same.
  await expect(dialog.getByTestId('import-spreadsheet-type-1')).toHaveValue('text');
  await dialog.getByTestId('import-spreadsheet-type-1').selectOption('number');
  await dialog.getByTestId('import-spreadsheet-submit').click();

  const result = dialog.getByTestId('import-spreadsheet-result');
  await expect(result).toBeVisible();
  await expect(result.getByTestId('import-spreadsheet-result-count')).toHaveText(
    'Cards imported: 2',
  );
  await expect(result.getByTestId('import-spreadsheet-result-warnings')).toContainText('Row 3');
  await expect(result.getByTestId('import-spreadsheet-done')).toBeFocused();
  await expect(topBar(page).getByTestId('board-title')).not.toHaveValue('Estimates');

  await result.getByTestId('import-spreadsheet-done').click();
  await expect(dialog).toHaveCount(0);
  await expect(topBar(page).getByTestId('board-title')).toHaveValue('Estimates');
  await expect
    .poll(async () => (await cardTitles(page, 'Estimates')).sort())
    .toEqual(['Build', 'Draw']);
});

test('a sheet that cannot be read leaves the one read before, and its picker', async ({ page }) => {
  await openApp(page);
  const inline = (reference: string, text: string): string =>
    cell(reference, 0, 'inlineStr', 0, `<is><t>${text}</t></is>`);
  // 65 columns are one past what a sheet may have.
  const letter = (at: number): string => String.fromCharCode(65 + at);
  const wide = Array.from({ length: 65 }, (_, at) => {
    const name = at < 26 ? letter(at) : `${letter(Math.floor(at / 26) - 1)}${letter(at % 26)}`;
    return inline(`${name}1`, `c${at}`);
  }).join('');
  const file = workbook({
    sheets: [
      {
        name: 'Tasks',
        xml: `<sheetData><row r="1">${inline('A1', 'Title')}</row><row r="2">${inline('A2', 'Kept')}</row></sheetData>`,
      },
      { name: 'Wide', xml: `<sheetData><row r="1">${wide}</row></sheetData>` },
    ],
  });
  await openImport(page);
  const dialog = page.getByTestId('import-spreadsheet-dialog');
  await dialog.getByText('Create a new board', { exact: true }).click();
  await dialog.getByTestId('import-spreadsheet-file').setInputFiles({
    name: 'Two sheets.xlsx',
    mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
    buffer: file,
  });
  await expect(dialog.getByTestId('import-spreadsheet-total')).toHaveText('Rows to import: 1');
  const sheet = dialog.getByTestId('import-spreadsheet-sheet');
  await sheet.selectOption('Wide');
  await expect(dialog.getByTestId('import-spreadsheet-error')).toBeVisible();
  await expect(sheet).toHaveValue('Tasks');
  await expect(dialog.getByTestId('import-spreadsheet-total')).toHaveText('Rows to import: 1');
  await dialog.getByTestId('import-spreadsheet-submit').click();
  await expect(dialog).toHaveCount(0);
  await expect.poll(() => cardTitles(page, 'Two sheets')).toEqual(['Kept']);
});

test('a CSV saved by Excel in Korean (CP949) is read as Korean', async ({ page }) => {
  await openApp(page);
  await openImport(page);
  const dialog = page.getByTestId('import-spreadsheet-dialog');
  await dialog.getByTestId('import-spreadsheet-file').setInputFiles({
    name: '회의.csv',
    mimeType: 'text/csv',
    buffer: Buffer.from(
      'c1a6b8f12cb4e3b4e70ac8b8c0c7b7cf20c1a4b8ae2cb9cec1f60abfb9bbea20b0cbc5e42cc7f6bfec0a',
      'hex',
    ),
  });
  await expect(dialog.getByTestId('import-spreadsheet-total')).toHaveText('Rows to import: 2');
  const preview = dialog.getByTestId('import-spreadsheet-preview');
  await expect(preview.locator('thead th')).toHaveText(['제목', '담당']);
  await expect(preview.locator('tbody tr').first()).toContainText('회의록 정리');
  await expect(dialog.getByTestId('import-spreadsheet-column-0')).toHaveValue('title');
});
