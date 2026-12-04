/**
 * The academic table and citation studio, on the backend in memory: opened
 * from a page's and a card's slash menu; a regression table built from the
 * example data and put into the page as a table; Word, Hangul and LaTeX
 * files saved; a CSV file read into a card's descriptive table; BibTeX
 * pasted and cited in APA and KCI, its reference list put in; a table
 * inside the body's grid but too large for its room refused before it goes
 * in, the studio working on, and one refused in the middle of a long line
 * whose rest it would send too; and on a phone (390 × 844) every field at
 * least 16 px, nothing wider than the screen, while on a desktop
 * (1280 × 800) the table shows whole.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { boardPath } from './address.ts';
import { openApp } from './shell.support.ts';
import { slash } from './tables.support.ts';
import { nameThePage, newWiki, pageBody } from './wiki.support.ts';

test.describe.configure({ mode: 'parallel', timeout: 90_000 });

const PHONE = { width: 390, height: 844 };
const DESKTOP = { width: 1280, height: 800 };

const studio = (page: Page): Locator => page.getByTestId('academic-studio');

const BIB = [
  '@article{kim2025, author = {Kim, Chulsoo and Lee, Younghee}, title = {Overconfidence and Earnings},',
  '  journal = {Journal of Accounting Research}, year = {2025}, volume = {63}, number = {1}, pages = {1--40},',
  '  doi = {10.1007/978-3-319-12345-6_3}}',
  '@article{kimlee2024, author = {김철수 and 이영희}, title = {경영자 과신과 이익조정},',
  '  journal = {회계학연구}, year = {2024}, volume = {49}, number = {2}, pages = {123--145}}',
].join('\n');

/** The address of the DOI in `BIB`, an underscore in it. */
const DOI = 'https://doi.org/10.1007/978-3-319-12345-6_3';

/** A new wiki's first page, named, its body ready to be written. */
async function newPage(page: Page): Promise<Locator> {
  await openApp(page);
  await newWiki(page, 'Thesis');
  await page.getByTestId('wiki-first-page').click();
  await nameThePage(page, 'Chapter 4');
  await expect(page.getByTestId('page-body')).toHaveAttribute('data-editor', 'ready');
  return pageBody(page);
}

/** Opens the studio from the body's slash menu, on an empty last line. */
async function openStudio(page: Page, body: Locator): Promise<void> {
  await body.click();
  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.press('Enter');
  await slash(page, 'academic', 'Academic table or citation');
  await expect(studio(page)).toBeVisible();
}

/** The fields of the studio whose text is smaller than 16 px. */
const smallFields = (page: Page): Promise<string[]> =>
  studio(page).evaluate((root) =>
    [...root.querySelectorAll('input:not([type="checkbox"]), select, textarea')].flatMap(
      (field) => {
        const size = Number.parseFloat(getComputedStyle(field).fontSize);
        return size < 16 ? [`${field.outerHTML.slice(0, 80)}: ${size}px`] : [];
      },
    ),
  );

/** Whether the page or the studio is wider than the screen. */
const overflows = (page: Page): Promise<boolean> =>
  page.evaluate(() => {
    const root = document.documentElement;
    const dialog = document.querySelector('[data-testid="academic-studio"]');
    const box = dialog?.getBoundingClientRect();
    return (
      root.scrollWidth > window.innerWidth ||
      (box !== undefined && (box.left < 0 || box.right > window.innerWidth + 0.5)) ||
      (dialog !== null && dialog.scrollWidth > dialog.clientWidth + 1)
    );
  });

for (const [name, size] of [
  ['phone', PHONE],
  ['desktop', DESKTOP],
] as const) {
  test(`a regression table from the example data goes into the page and into files (${name})`, async ({
    page,
  }) => {
    await page.setViewportSize(size);
    const body = await newPage(page);
    await openStudio(page, body);

    await studio(page).getByRole('button', { name: 'Use example data' }).click();
    await expect(page.getByTestId('academic-data-summary')).toContainText(
      '48 rows, 8 columns (6 numeric)',
    );
    await page.getByTestId('academic-winsorize').check();
    if (name === 'phone') expect(await smallFields(page)).toEqual([]);
    expect(await overflows(page)).toBe(false);

    await studio(page).getByRole('tab', { name: 'Table' }).click();
    await page.getByTestId('academic-kind').selectOption('regression');
    const model = page.getByTestId('academic-model').first();
    await model.getByRole('checkbox', { name: 'industry' }).check();
    await studio(page).getByRole('button', { name: 'Add model' }).click();
    await page
      .getByTestId('academic-model')
      .nth(1)
      .getByRole('checkbox', { name: 'year' })
      .last()
      .check();
    const preview = page.getByTestId('academic-preview');
    await expect(preview.locator('figcaption')).toHaveText('Table 3. Regression results');
    await expect(preview.locator('thead tr').first()).toHaveText(/\(1\)\s*\(2\)/);
    await expect(preview.locator('tbody tr').filter({ hasText: 'industry FE' })).toContainText(
      /Yes\s*Yes/,
    );
    await expect(preview.locator('tbody tr').filter({ hasText: 'year FE' })).toContainText(
      /No\s*Yes/,
    );
    await expect(preview).toContainText('heteroskedasticity-robust (HC1)');
    await expect(preview).toContainText('winsorized at the 1st and 99th percentiles');
    if (name === 'phone') expect(await smallFields(page)).toEqual([]);
    expect(await overflows(page)).toBe(false);

    for (const [label, extension] of [
      ['Word (.docx)', '.docx'],
      ['Hangul (.hwpx)', '.hwpx'],
      ['LaTeX (.tex)', '.tex'],
    ] as const) {
      const saved = page.waitForEvent('download');
      await studio(page).getByRole('button', { name: label }).click();
      const download = await saved;
      // WebKit saves the spaces of a name as underscores.
      expect(download.suggestedFilename().replaceAll('_', ' ')).toBe(
        `Table 3. Regression results${extension}`,
      );
      const stream = await download.createReadStream();
      const chunks: Buffer[] = [];
      for await (const chunk of stream) chunks.push(chunk as Buffer);
      const bytes = Buffer.concat(chunks);
      if (extension === '.tex') expect(bytes.toString('utf8')).toContain('\\toprule');
      else expect(bytes.subarray(0, 2).toString('latin1')).toBe('PK');
    }

    await studio(page).getByRole('button', { name: 'Insert into body' }).click();
    await expect(page.getByTestId('academic-status')).toHaveText('Put into the body.');
    await page.keyboard.press('Escape');
    await expect(studio(page)).toHaveCount(0);
    await expect(body.locator('table')).toHaveCount(1);
    await expect(body.locator('table')).toContainText('Adj. R²');
    await expect(body.locator('table')).toContainText('industry FE');
    await expect(body).toContainText('Table 3. Regression results');
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    ).toBe(true);
  });
}

test('BibTeX pasted is cited in APA and KCI, and its reference list goes in', async ({ page }) => {
  await page.setViewportSize(PHONE);
  const body = await newPage(page);
  await body.click();
  await page.keyboard.type('Prior work finds this ');
  await slash(page, '인용', 'Academic table or citation');
  await expect(studio(page)).toBeVisible();

  await studio(page).getByRole('tab', { name: 'Citations' }).click();
  await page.getByTestId('academic-cite-paste').fill(BIB);
  await studio(page).getByRole('button', { name: 'Add references' }).click();
  const references = page.getByTestId('academic-references');
  await references.getByRole('checkbox').first().check();
  await expect(page.getByTestId('academic-citation')).toHaveText('(Kim & Lee, 2025)');
  await page.getByTestId('academic-cite-style').selectOption('kci');
  await expect(page.getByTestId('academic-citation')).toHaveText('Kim and Lee(2025)');
  await references.getByRole('checkbox').first().uncheck();
  await references.getByRole('checkbox').nth(1).check();
  await expect(page.getByTestId('academic-citation')).toHaveText('김철수·이영희(2024)');
  await page.getByTestId('academic-cite-style').selectOption('apa');
  await expect(page.getByTestId('academic-citation')).toHaveText('(김철수, 이영희, 2024)');
  await expect(page.getByTestId('academic-bibliography').locator('li')).toHaveText([
    '김철수, 이영희 (2024). 경영자 과신과 이익조정. 회계학연구, 49(2), 123–145.',
    `Kim, C., & Lee, Y. (2025). Overconfidence and Earnings. Journal of Accounting Research, 63(1), 1–40. ${DOI}`,
  ]);
  expect(await smallFields(page)).toEqual([]);
  expect(await overflows(page)).toBe(false);

  await studio(page).getByRole('button', { name: 'Insert citation' }).click();
  await studio(page).getByRole('button', { name: 'Insert reference list' }).click();
  await page.keyboard.press('Escape');
  await expect(body).toContainText('Prior work finds this (김철수, 이영희, 2024)');
  await expect(body.locator('h2')).toHaveText('References');
  await expect(body.locator('em', { hasText: 'Journal of Accounting Research' })).toHaveCount(1);
  // The address goes in as written, a link to itself: no backslash before its underscore.
  await expect(body.locator(`a[href="${DOI}"]`)).toHaveText(DOI);
  await expect(body).not.toContainText('\\');
});

test("a CSV file becomes a card body's descriptive table with its codebook", async ({ page }) => {
  await page.setViewportSize(DESKTOP);
  await page.goto('/');
  await expect(page.getByTestId('board-page')).toBeVisible();
  const place = await page.evaluate(async () => {
    const { backend } = window.fvociDev;
    const [workspace] = await backend.workspaces();
    const boards = await backend.boards(workspace?.id ?? '');
    const board = boards.find((each) => each.title.startsWith('Getting started'));
    if (!board) throw new Error('no board');
    const [view] = await backend.views(board.id);
    const card = (await backend.cards(board.id)).find((each) => each.title === 'Write in the body');
    if (!card) throw new Error('no card');
    return { boardId: board.id, viewId: view?.id ?? '', cardId: card.id };
  });
  await page.goto(boardPath(place.boardId, place.viewId, place.cardId));
  await expect(page.getByTestId('card-body')).toHaveAttribute('data-editor', 'ready');
  const body = page.getByTestId('card-body').locator('[contenteditable]').first();
  await openStudio(page, body);

  await page.getByTestId('academic-data-file').setInputFiles({
    name: 'firms.csv',
    mimeType: 'text/csv',
    buffer: Buffer.from('firm,roa,size\nA,0.05,10.1\nB,-0.02,9.2\nC,0.09,11\nD,NA,9.8\n'),
  });
  await expect(page.getByTestId('academic-data-summary')).toHaveText(
    'firms.csv: 4 rows, 3 columns (2 numeric)',
  );
  await studio(page).getByRole('textbox', { name: 'Label of size' }).fill('Firm size');
  await studio(page).getByRole('textbox', { name: 'Unit of size' }).fill('ln assets');
  await studio(page).getByRole('tab', { name: 'Table' }).click();
  const preview = page.getByTestId('academic-preview');
  await expect(preview.locator('tbody tr')).toHaveCount(2);
  await expect(preview.locator('tbody tr').nth(1)).toContainText('Firm size (ln assets)');
  await expect(preview.locator('tbody tr').first().locator('td').nth(1)).toHaveText('3');
  await studio(page).getByText('Add the codebook table').click();
  await studio(page).getByRole('button', { name: 'Insert into body' }).click();
  await page.keyboard.press('Escape');
  await expect(studio(page)).toHaveCount(0);
  await expect(body.locator('table')).toHaveCount(2);
  await expect(body.locator('table').first()).toContainText('Median');
  await expect(body.locator('table').nth(1)).toContainText('ln assets');
});

test('a table too large for the body is refused before it goes in, and the studio works on', async ({
  page,
}) => {
  await page.setViewportSize(DESKTOP);
  const body = await newPage(page);
  await openStudio(page, body);

  // Fifteen variables of long names: inside 200 × 20, over what the room takes at once.
  const names = Array.from({ length: 15 }, (_, at) => `v${at}_${'x'.repeat(4000)}`);
  const rows = Array.from({ length: 5 }, (_, row) => names.map((_, at) => row * at).join(','));
  await page.getByTestId('academic-data-file').setInputFiles({
    name: 'wide.csv',
    mimeType: 'text/csv',
    buffer: Buffer.from([names.join(','), ...rows].join('\n')),
  });
  await expect(page.getByTestId('academic-data-summary')).toContainText('5 rows, 15 columns');
  await studio(page).getByRole('tab', { name: 'Table' }).click();
  await expect(page.getByTestId('academic-preview').locator('tbody tr')).toHaveCount(15);
  await studio(page).getByRole('button', { name: 'Insert into body' }).click();
  await expect(page.getByTestId('academic-status')).toHaveText(
    'This table is too large to put into the body at once. Save this one as a file instead.',
  );
  await expect(body.locator('table')).toHaveCount(0);

  await studio(page).getByRole('tab', { name: 'Data' }).click();
  await studio(page).getByRole('button', { name: 'Use example data' }).click();
  await studio(page).getByRole('tab', { name: 'Table' }).click();
  await studio(page).getByRole('button', { name: 'Insert into body' }).click();
  await expect(page.getByTestId('academic-status')).toHaveText('Put into the body.');
  await page.keyboard.press('Escape');
  await expect(body.locator('table')).toHaveCount(1);
  await expect(body.locator('table')).toContainText('roa');
  await expect(page.getByText('was too large to send')).toHaveCount(0);
});

test('a table that fits alone is refused in the middle of a long line, whose rest it would send too', async ({
  page,
}) => {
  await page.setViewportSize(DESKTOP);
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const body = await newPage(page);
  await body.click();
  await page.keyboard.press('ControlOrMeta+End');
  const tail = 'the rest of the line. '.repeat(1000).slice(0, 20_000);
  await page.keyboard.type('Before ');
  await page.keyboard.insertText(tail);
  await page.keyboard.press('ControlOrMeta+Home');
  await expect(body.locator('p').first()).toHaveText(`Before ${tail}`);
  // After "Before ", where a slash opens the menu.
  for (const key of Array.from('Before ', () => 'ArrowRight')) await page.keyboard.press(key);
  await slash(page, 'academic', 'Academic table or citation');
  await expect(studio(page)).toBeVisible();

  // Ten variables of long names: under what the room takes at once, but not with 20 KB more.
  const names = Array.from({ length: 10 }, (_, at) => `v${at}_${'x'.repeat(4000)}`);
  const rows = Array.from({ length: 5 }, (_, row) => names.map((_, at) => row * at).join(','));
  // As a script sets a file, the field's input and change events in one task.
  await page.getByTestId('academic-data-file').setInputFiles({
    name: 'long.csv',
    mimeType: 'text/csv',
    buffer: Buffer.from([names.join(','), ...rows].join('\n')),
  });
  await expect(page.getByTestId('academic-data-summary')).toContainText('5 rows, 10 columns');
  await studio(page).getByRole('tab', { name: 'Table' }).click();
  await studio(page).getByRole('button', { name: 'Insert into body' }).click();
  await expect(page.getByTestId('academic-status')).toHaveText(
    'This table is too large to put into the body at once. Save this one as a file instead.',
  );
  await expect(body.locator('table')).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(studio(page)).toHaveCount(0);
  await expect(body.locator('p').first()).toHaveText(`Before ${tail}`);

  // On a line of its own the same table goes in, and stays.
  await openStudio(page, body);
  await studio(page).getByRole('tab', { name: 'Table' }).click();
  await studio(page).getByRole('button', { name: 'Insert into body' }).click();
  await expect(page.getByTestId('academic-status')).toHaveText('Put into the body.');
  await page.keyboard.press('Escape');
  await expect(body.locator('table')).toHaveCount(1);
  await expect(body.locator('p').first()).toHaveText(`Before ${tail}`);
  await expect(page.getByText('was too large to send')).toHaveCount(0);
  expect(errors).toEqual([]);
});
