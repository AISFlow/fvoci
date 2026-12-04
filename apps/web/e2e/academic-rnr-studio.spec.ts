/**
 * The journal R&R studio, on the backend in memory (Chromium and WebKit):
 * a board made from the "Journal R&R Revision Matrix" template with its
 * three views; the studio opened from the view's "…"; the sample letter
 * read, an item corrected, and the items added as cards in one step that
 * one undo takes back; a Word letter whose comments are an automatic list;
 * a response typed into a card's body counted in the coverage; the letter
 * saved as LaTeX, Word, Hangul and Markdown; and on a phone (390 × 844)
 * every field at least 16 px, every control at least 44 px, nothing wider
 * than the screen, and "Back" closing the studio on its board, while on a
 * desktop (1280 × 800) the studio is a window.
 */
import { readFile } from 'node:fs/promises';

import { expect, test, type Locator, type Page } from '@playwright/test';

import { zip } from '../tests/support/viewer-files.ts';

import { card, dialog as cardDialog } from './kanban.support.ts';
import { primaryKey } from './keyboard.support.ts';
import { openApp, showSidebar, sidebar } from './shell.support.ts';

test.describe.configure({ mode: 'parallel', timeout: 90_000 });

const PHONE = { width: 390, height: 844 };
const DESKTOP = { width: 1280, height: 800 };

const studio = (page: Page): Locator => page.getByTestId('rnr-studio');
const codes = (page: Page): Promise<string[]> =>
  studio(page).getByTestId('rnr-item-code').allTextContents();

interface Dev {
  backend: {
    workspaces: () => Promise<{ id: string }[]>;
    boards: (workspaceId: string) => Promise<{ id: string; title: string }[]>;
    cards: (boardId: string) => Promise<{ title: string }[]>;
  };
}

/** How many cards the board called `title` has, as the backend has them. */
function cardCount(page: Page, title: string): Promise<number> {
  return page.evaluate(async (wanted) => {
    const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
    const [workspace] = await backend.workspaces();
    if (!workspace) throw new Error('no workspace');
    const board = (await backend.boards(workspace.id)).find((each) => each.title === wanted);
    return board ? (await backend.cards(board.id)).length : -1;
  }, title);
}

/** A new board from the R&R template, opened. */
async function newRnrBoard(page: Page, title: string): Promise<void> {
  await openApp(page);
  await showSidebar(page);
  await sidebar(page).getByTestId('add-board').click();
  const picker = page.getByTestId('template-picker');
  await picker.getByTestId('new-title').fill(title);
  await picker.getByTestId('use-template-academic-rnr').click();
  await expect(page.getByTestId('board-page')).toBeVisible();
  await expect(page.getByTestId('view-header')).toContainText('Board by reviewer');
}

async function openStudio(page: Page): Promise<void> {
  await page.getByTestId('view-header').locator('[data-tool="more"]').click();
  await page.getByRole('menuitem', { name: 'R&R Studio' }).click();
  await expect(studio(page)).toBeVisible();
}

/** The fields of the studio whose text is smaller than 16 px. */
const smallFields = (page: Page): Promise<string[]> =>
  studio(page).evaluate((root) =>
    [...root.querySelectorAll('input, select, textarea')].flatMap((field) => {
      const size = Number.parseFloat(getComputedStyle(field).fontSize);
      return size < 16 ? [`${field.outerHTML.slice(0, 80)}: ${size}px`] : [];
    }),
  );

/** The controls of the studio shown that a finger cannot hit: less than 44 px high. */
const smallTargets = (page: Page): Promise<string[]> =>
  studio(page).evaluate((root) =>
    [...root.querySelectorAll('button, select, input, summary, [role="tab"]')].flatMap((one) => {
      const box = one.getBoundingClientRect();
      if (box.width === 0 || box.height === 0) return [];
      return box.height < 43.5 ? [`${one.outerHTML.slice(0, 80)}: ${box.height}px`] : [];
    }),
  );

/** Whether the page or the studio is wider than the screen. */
const overflows = (page: Page): Promise<boolean> =>
  page.evaluate(() => {
    const root = document.documentElement;
    const dialog = document.querySelector('[data-testid="rnr-studio"]');
    const box = dialog?.getBoundingClientRect();
    return (
      root.scrollWidth > window.innerWidth ||
      (box !== undefined && (box.left < -0.5 || box.right > window.innerWidth + 0.5)) ||
      (dialog !== null && dialog.scrollWidth > dialog.clientWidth + 1)
    );
  });

for (const [name, size] of [
  ['phone', PHONE],
  ['desktop', DESKTOP],
] as const) {
  test(`the sample letter becomes cards, their coverage and a response letter (${name})`, async ({
    page,
  }, info) => {
    test.skip(
      info.project.name !== (name === 'phone' ? 'mobile' : 'desktop'),
      'a phone on the phone project, a desktop on the desktop one',
    );
    await page.setViewportSize(size);
    await newRnrBoard(page, 'Revision of JAAI-0142');
    await openStudio(page);

    await studio(page).getByRole('button', { name: 'Try a sample letter' }).click();
    await expect(studio(page).getByTestId('rnr-item')).toHaveCount(11);
    expect(await codes(page)).toEqual([
      'AE.1',
      'AE.2',
      'R1.1',
      'R1.2',
      'R1.3',
      'R1.4',
      'R1.5',
      'R2.1',
      'R2.2',
      'R2.3',
      'R2.4',
    ]);
    await studio(page).getByRole('combobox', { name: 'Severity of R1.2' }).selectOption('minor');
    if (name === 'phone') {
      expect(await smallFields(page)).toEqual([]);
      expect(await smallTargets(page)).toEqual([]);
    } else {
      const box = await studio(page).boundingBox();
      expect(box?.width).toBeLessThan(DESKTOP.width);
    }
    expect(await overflows(page)).toBe(false);

    await studio(page).getByTestId('rnr-materialize').click();
    await expect(studio(page).getByTestId('rnr-status')).toHaveText('Cards added: 11');
    expect(await cardCount(page, 'Revision of JAAI-0142')).toBe(11);

    await studio(page).getByRole('tab', { name: 'Coverage' }).click();
    await expect(studio(page).getByTestId('rnr-progress-reviewer1')).toContainText('0/5');
    await expect(studio(page).getByTestId('rnr-progress-associate')).toContainText('0/2');
    await expect(studio(page).getByTestId('rnr-entry-no-response')).toHaveCount(11);
    expect(await overflows(page)).toBe(false);

    await studio(page).getByRole('tab', { name: 'Response letter' }).click();
    await studio(page)
      .getByTestId('rnr-meta-journal')
      .fill('Journal of Applied Accounting Inquiry');
    await studio(page).getByTestId('rnr-meta-id').fill('JAAI-2026-0142');
    await studio(page).getByTestId('rnr-meta-language').selectOption('en');
    if (name === 'phone') {
      expect(await smallFields(page)).toEqual([]);
      expect(await smallTargets(page)).toEqual([]);
    }
    expect(await overflows(page)).toBe(false);
    for (const kind of ['tex', 'docx', 'hwpx', 'md'] as const) {
      const saved = page.waitForEvent('download');
      await studio(page).getByTestId(`rnr-save-${kind}`).click();
      const download = await saved;
      expect(download.suggestedFilename()).toBe(`response-letter-JAAI-2026-0142.${kind}`);
      if (kind === 'tex') {
        // A browser elsewhere (WebKit in its container) has no path to give: a copy is kept here.
        const kept = info.outputPath('response-letter.tex');
        await download.saveAs(kept);
        const tex = await readFile(kept, 'utf8');
        expect(tex).toContain('\\documentclass');
        expect(tex).toContain('\\rnrsource{Associate Editor}');
        expect(tex).toContain('\\usepackage{kotex}');
      }
    }
    if (name === 'phone') {
      // "Back" closes the studio, and the board stays.
      await page.goBack();
      await expect(studio(page)).toHaveCount(0);
      await expect(page.getByTestId('board-page')).toBeVisible();
    }
  });
}

test('one undo takes back every card the studio added', async ({ page }, info) => {
  test.skip(info.project.name !== 'desktop', 'the keyboard of a desktop');
  await page.setViewportSize(DESKTOP);
  await newRnrBoard(page, 'Undo board');
  await openStudio(page);
  await studio(page).getByRole('button', { name: 'Try a sample letter' }).click();
  await studio(page).getByTestId('rnr-materialize').click();
  await expect(studio(page).getByTestId('rnr-status')).toHaveText('Cards added: 11');
  await page.keyboard.press('Escape');
  await expect(studio(page)).toHaveCount(0);
  await page.keyboard.press(await primaryKey(page, 'z'));
  await expect.poll(() => cardCount(page, 'Undo board')).toBe(0);
  await page.keyboard.press(await primaryKey(page, 'Shift+z'));
  await expect.poll(() => cardCount(page, 'Undo board')).toBe(11);
});

const W = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const XML = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';

/** A Word decision letter whose comments are an automatic numbered list. */
function wordLetter(): Buffer {
  const p = (text: string, listed = false): string =>
    `<w:p>${listed ? '<w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr>' : ''}<w:r><w:t>${text}</w:t></w:r></w:p>`;
  const body = [
    p('심사위원 1'),
    p('주요 의견'),
    p('표본 기간을 2024년까지 늘려 주십시오.', true),
    p('내생성 문제를 다루어 주십시오.', true),
    p('기타 의견'),
    p('오탈자를 고쳐 주십시오.', true),
  ].join('');
  const numbering = `${XML}<w:numbering xmlns:w="${W}"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>`;
  return zip([
    { name: '[Content_Types].xml', data: Buffer.from(`${XML}<Types/>`) },
    {
      name: 'word/document.xml',
      data: Buffer.from(`${XML}<w:document xmlns:w="${W}"><w:body>${body}</w:body></w:document>`),
    },
    { name: 'word/numbering.xml', data: Buffer.from(numbering) },
  ]);
}

test('a Word letter is read, and a response typed into a card is counted', async ({
  page,
}, info) => {
  test.skip(info.project.name !== 'desktop', 'a card dialog beside the board');
  await page.setViewportSize(DESKTOP);
  await newRnrBoard(page, 'Word letter board');
  await openStudio(page);
  await studio(page).getByTestId('rnr-file').setInputFiles({
    name: '심사결과.docx',
    mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    buffer: wordLetter(),
  });
  await expect(studio(page).getByTestId('rnr-item')).toHaveCount(3);
  expect(await codes(page)).toEqual(['R1.1', 'R1.2', 'R1.3']);
  await expect(studio(page).getByRole('combobox', { name: 'Severity of R1.3' })).toHaveValue(
    'editorial',
  );
  await studio(page).getByTestId('rnr-materialize').click();
  await expect(studio(page).getByTestId('rnr-status')).toHaveText('Cards added: 3');
  await page.keyboard.press('Escape');
  await expect(studio(page)).toHaveCount(0);

  await card(page, '표본 기간을 2024년까지 늘려 주십시오').click();
  await expect(cardDialog(page)).toBeVisible();
  const body = page.getByTestId('card-body');
  await expect(body).toHaveAttribute('data-editor', 'ready');
  const editable = body.locator('[contenteditable]').first();
  await expect(editable.locator('h2')).toHaveCount(3);
  await expect(editable.locator('blockquote')).toContainText('표본 기간을 2024년까지');
  // The empty line under "Author Response".
  await editable.locator('h2').nth(1).locator('xpath=following-sibling::p[1]').click();
  await page.keyboard.type('We extended the sample to 2024.');
  await page.keyboard.press('Escape');
  await expect(cardDialog(page)).toHaveCount(0);

  await openStudio(page);
  await studio(page).getByRole('tab', { name: 'Coverage' }).click();
  await studio(page).getByTestId('rnr-read-again').click();
  await expect(studio(page).getByTestId('rnr-entry-no-response')).toHaveCount(2);
  await studio(page).getByTestId('rnr-filter-empty').click();
  await expect(studio(page).getByTestId('rnr-entry')).toHaveCount(2);
});
