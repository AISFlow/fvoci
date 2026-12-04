/**
 * The document studio (`/w/…/containers/…/files/…/studio`): a Word document
 * opened from the viewer of a card's attachment, edited on its A4 page, a
 * draft kept as it is edited and offered back, a Markdown file opened beside
 * it as a second tab, the tabs gone through by key, a new version saved; the
 * panel's outline and versions; and the phone at 390 by 844, where nothing
 * goes past the screen's width and Back takes the panel away. A card's text
 * file, which the viewer does not show, opens in the studio from its row, and
 * prints once and whole. In a diary, where no draft is kept, the browser's
 * Back asks before changes are lost. On a phone a banner's buttons go under
 * its text, and the versions under it can still be gone back to; a table in a
 * table's cell is drawn in that cell.
 *
 * The preview's data live in the page: a file attached is gone when the page
 * loads again, and its identifiers are counted again from the start. After a
 * reload the same file is put back, under the same identifier, for the draft
 * kept on this browser to be offered back on it.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { hangulDocument, wordDocument, wordDocumentOf } from '../tests/support/studio-files.ts';

import { ON_A_DAY, switchTo } from './diary.support.ts';
import {
  asked,
  boot,
  changedInDiary,
  openStudio as openAt,
  refuseDrafts,
  studioPath,
  typeThenBack,
  upload,
  writeOver,
} from './document-studio.support.ts';
import { attach, openCard, viewer } from './file-viewer.support.ts';
import { openApp, showSidebar, sidebar } from './shell.support.ts';
import { goInside } from './wiki.support.ts';

const DOCX = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
const NOTES = '# Notes\n\nFirst line of the notes.\n\n## Part two\n\nMore of them.\n';
const DRAFTS = 'fvoci:studio-draft:';

const studio = (page: Page): Locator => page.getByTestId('document-studio');
const tabs = (page: Page): Locator => page.getByTestId('studio-tab');
const saveState = (page: Page): Locator => page.getByTestId('studio-save-state');

/** Whether the page runs as on an Apple device: its keys are ⌘ and ⌃. */
const isApple = (page: Page): Promise<boolean> =>
  page.evaluate(() => /Mac|iPhone|iPad|iPod/.test(navigator.platform));

/** The field of the paragraph whose text is `value`. */
async function fieldOf(page: Page, value: string): Promise<Locator> {
  const fields = page.locator('textarea[data-studio-block]');
  await expect(fields.first()).toBeVisible();
  const index = await fields.evaluateAll(
    (all, text) => all.findIndex((one) => (one as HTMLTextAreaElement).value === text),
    value,
  );
  expect(index, `a paragraph reading "${value}"`).toBeGreaterThanOrEqual(0);
  return fields.nth(index);
}

const draftKeys = (page: Page): Promise<string[]> =>
  page.evaluate(
    (prefix) => Object.keys(localStorage).filter((key) => key.startsWith(prefix)),
    DRAFTS,
  );

/** Attaches the Word document and opens it in the studio from the viewer. */
async function openStudio(page: Page): Promise<void> {
  await openCard(page);
  const row = await attach(page, 'studio-report.docx', Buffer.from(wordDocument()), DOCX);
  await row.getByRole('link', { name: 'studio-report.docx' }).click();
  await expect(viewer(page)).toBeVisible();
  await page.getByTestId('file-viewer-studio').click();
  await expect(viewer(page)).toBeHidden();
  await expect(studio(page)).toHaveAttribute('data-status', 'ready');
  await expect(page).toHaveURL(/\/containers\/[^/]+\/files\/[^/]+\/studio$/);
}

/** Opens the panel, if it is not open, on one of its tabs. */
async function panel(page: Page, tab: 'outline' | 'versions'): Promise<void> {
  const toggle = page.getByTestId('studio-inspector-toggle');
  if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
  await page.getByTestId(`studio-inspector-${tab}`).click();
}

test.describe('document studio', () => {
  test('edits a Word document, keeps a draft, goes between tabs and saves a version', async ({
    page,
  }) => {
    await openStudio(page);
    await expect(page.getByTestId('studio-title')).toHaveText('studio-report.docx');
    await expect(page.getByTestId('studio-version')).toHaveText('v1');
    await expect(page.getByTestId('studio-paper')).toHaveAttribute('data-width', 'a4');
    await expect(page.getByTestId('studio-table')).toBeVisible();
    await expect(page.getByTestId('studio-block-locked')).toContainText('Beforeafter tab');
    await expect(page.getByTestId('studio-save')).toBeDisabled();

    // Edited: the state says so, the tab is marked, and a draft is kept on this browser
    // as the typing rests, before anything leaves the page.
    const hello = await fieldOf(page, 'Hello world');
    await hello.fill('Hello studio world');
    await expect(saveState(page)).toHaveAttribute('data-state', 'editing');
    await expect(tabs(page).first()).toHaveAttribute('data-dirty', 'true');
    await expect.poll(() => draftKeys(page)).toHaveLength(1);

    // A second document, from the container's files: a Markdown file as text.
    await uploadThroughApi(page, 'notes.md', new TextEncoder().encode(NOTES), 'text/markdown');
    await page.getByTestId('studio-open').click();
    await page.getByTestId('studio-open-file').filter({ hasText: 'notes.md' }).click();
    await expect(tabs(page)).toHaveCount(2);
    await expect(studio(page)).toHaveAttribute('data-kind', 'text');
    await expect(page.getByTestId('studio-text-field')).toHaveValue(NOTES);

    // Back to the first by key: what was typed there is still there.
    const apple = await isApple(page);
    await page.keyboard.press(apple ? 'Control+1' : 'Alt+1');
    await expect(studio(page)).toHaveAttribute('data-kind', 'package');
    await expect(tabs(page).first()).toHaveAttribute('data-selected', 'true');
    await expect(await fieldOf(page, 'Hello studio world')).toBeVisible();

    // Closing it asks first; the changes stay as a draft, offered when it opens again.
    await page.getByTestId('studio-tab-close').first().click();
    await page.getByRole('alertdialog').getByRole('button', { name: 'Close' }).click();
    await expect(tabs(page)).toHaveCount(1);
    await page.getByTestId('studio-open').click();
    await page.getByTestId('studio-open-file').filter({ hasText: 'studio-report.docx' }).click();
    await expect(page.getByTestId('studio-draft-offer')).toBeVisible();
    await expect(await fieldOf(page, 'Hello world')).toBeVisible();
    await page.getByTestId('studio-draft-restore').click();
    await expect(await fieldOf(page, 'Hello studio world')).toBeVisible();
    await expect(saveState(page)).toHaveAttribute('data-state', 'restored');

    // Saved by key as a new version: the draft goes.
    await page.keyboard.press(apple ? 'Meta+s' : 'Control+s');
    await expect(page.getByTestId('studio-version')).toHaveText('v2');
    await expect(saveState(page)).toHaveAttribute('data-state', 'saved');
    await expect.poll(() => draftKeys(page)).toHaveLength(0);

    // The panel: the outline goes to a heading, the figures, and both versions.
    await panel(page, 'outline');
    const items = page.getByTestId('studio-outline-item');
    await expect(items).toHaveText(['Studio report', 'Second part']);
    await expect(page.getByTestId('studio-stats-paragraphs')).not.toHaveText('0');
    await items.last().click();
    await expect(await fieldOf(page, 'Second part')).toBeFocused();
    // The panel's tabs go by the arrow keys, as tabs do.
    await panel(page, 'outline');
    await page.getByTestId('studio-inspector-outline').focus();
    await page.keyboard.press('ArrowRight');
    const versions = page.getByTestId('studio-inspector-versions');
    await expect(versions).toBeFocused();
    await expect(versions).toHaveAttribute('aria-selected', 'true');
    await expect(page.getByTestId('file-versions-list').locator('li[data-version]')).toHaveCount(2);
  });

  test('comes back at its address after a reload, with its tabs, and offers the draft back', async ({
    page,
  }) => {
    await openStudio(page);
    await (await fieldOf(page, 'Hello world')).fill('Typed before the reload');
    await expect.poll(() => draftKeys(page)).toHaveLength(1);
    const address = page.url();
    // Changes not saved: the browser asks before the page goes, and is told to go on.
    page.on('dialog', (dialog) => void dialog.accept());
    await page.reload();
    await expect(page).toHaveURL(address);
    await expect(studio(page)).toBeVisible();
    await expect(tabs(page)).toHaveCount(1);
    // The preview forgot the file attached; the draft is still on this browser.
    await expect(page.getByTestId('studio-failed')).toBeVisible();
    expect(await draftKeys(page)).toHaveLength(1);

    // The same file put back takes the same identifier: opened again, the draft is offered.
    const fileId = /\/files\/([^/]+)\/studio$/.exec(new URL(address).pathname)?.[1];
    expect(await uploadThroughApi(page, 'studio-report.docx', wordDocument(), DOCX)).toBe(
      fileId && decodeURIComponent(fileId),
    );
    await page.getByTestId('studio-failed').getByRole('button', { name: 'Try again' }).click();
    await expect(studio(page)).toHaveAttribute('data-status', 'ready');
    await expect(page.getByTestId('studio-draft-offer')).toBeVisible();
    await page.getByTestId('studio-draft-restore').click();
    await expect(await fieldOf(page, 'Typed before the reload')).toBeVisible();
    await expect(saveState(page)).toHaveAttribute('data-state', 'restored');
  });

  test("opens a card's text file in the studio from its row", async ({ page }) => {
    await openCard(page);
    const row = await attach(page, 'notes.md', Buffer.from(NOTES), 'text/markdown');
    await row.getByTestId('attachment-studio').click();
    await expect(studio(page)).toHaveAttribute('data-status', 'ready');
    await expect(studio(page)).toHaveAttribute('data-kind', 'text');
    await expect(page.getByTestId('studio-text-field')).toHaveValue(NOTES);

    // Printed, the text is there once and whole, in any mode: never the field.
    const preview = page.getByTestId('studio-text-preview');
    for (const mode of ['split', 'edit'] as const) {
      await page.emulateMedia({ media: 'screen' });
      await page.getByTestId(`studio-mode-${mode}`).click();
      await page.emulateMedia({ media: 'print' });
      await expect(page.getByTestId('studio-text-field'), mode).toBeHidden();
      await expect(preview, mode).toBeVisible();
      await expect(preview, mode).toContainText('More of them.');
    }
  });

  test("asks before the browser's Back loses changes no draft is kept of (a diary)", async ({
    page,
  }) => {
    await openApp(page);
    await switchTo(page, 'My space');
    await showSidebar(page);
    await sidebar(page).getByTestId('open-diary').click();
    await expect(page).toHaveURL(ON_A_DAY);
    const [, diaryId = ''] = ON_A_DAY.exec(page.url()) ?? [];
    const fileId = await uploadThroughApi(
      page,
      'diary-note.docx',
      wordDocument(),
      DOCX,
      `/containers/${diaryId}/`,
    );
    const workspace = new URL(page.url()).pathname.split('/')[2] ?? '';
    await goInside(page, `/w/${workspace}/containers/${diaryId}/files/${fileId}/studio`);
    await expect(studio(page)).toHaveAttribute('data-status', 'ready');
    await expect(page.getByTestId('studio-no-drafts')).toBeVisible();
    await (await fieldOf(page, 'Hello world')).fill('Kept in this page only');
    await expect(saveState(page)).toHaveAttribute('data-state', 'editing');

    const asked = page.getByRole('alertdialog');
    await page.goBack();
    await expect(asked).toContainText('Leave without saving?');
    await expect(studio(page)).toBeVisible();
    await asked.getByRole('button', { name: 'Cancel' }).click();
    await expect(await fieldOf(page, 'Kept in this page only')).toBeVisible();
    // Asked again on the next Back; going ahead leaves the studio.
    await page.goBack();
    await asked.getByRole('button', { name: 'Leave' }).click();
    await expect(studio(page)).toBeHidden();
  });

  test('opens a Hangul document, and on a phone nothing goes past the screen', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openCard(page);
    const name = 'report.hwpx';
    const row = await attach(page, name, Buffer.from(hangulDocument()), 'application/hwp+zip');
    await row.getByRole('link', { name }).click();
    await expect(viewer(page)).toBeVisible();
    await page.getByTestId('file-viewer-studio').click();
    await expect(studio(page)).toHaveAttribute('data-status', 'ready');
    await expect(await fieldOf(page, '보고서 제목')).toBeVisible();
    await expect(page.getByTestId('studio-table')).toBeVisible();
    await expect(await fieldOf(page, '칸 둘')).toBeVisible();

    const overflow = (): Promise<number> =>
      page.evaluate(
        () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
      );
    expect(await overflow()).toBe(0);
    // Under a finger (a coarse pointer) the header's controls are 44 pixels at least.
    const coarse = await page.evaluate(() => matchMedia('(pointer: coarse)').matches);
    for (const control of [
      'studio-save',
      'studio-inspector-toggle',
      'studio-back',
      'studio-open',
    ]) {
      const box = await page.getByTestId(control).boundingBox();
      expect(box?.height ?? 0, control).toBeGreaterThanOrEqual(coarse ? 44 : 32);
    }

    // The panel is over the document; Back takes it away and leaves the studio open.
    await panel(page, 'outline');
    await expect(page.getByTestId('studio-outline')).toBeVisible();
    await expect(page.locator('main.studio-scroll')).toHaveAttribute('inert', '');
    expect(await overflow()).toBe(0);
    await page.goBack();
    await expect(page.getByTestId('studio-outline')).toBeHidden();
    await expect(studio(page)).toBeVisible();
    expect(await overflow()).toBe(0);

    // Printed, the page is the document alone: no header, tabs or app around it.
    await page.emulateMedia({ media: 'print' });
    await expect(page.getByTestId('studio-paper')).toBeVisible();
    await expect(await fieldOf(page, '보고서 제목')).toBeVisible();
    for (const hidden of ['studio-header', 'studio-tab-bar', 'studio-tools']) {
      await expect(page.getByTestId(hidden), hidden).toBeHidden();
    }
    const shown = await page.evaluate(
      () =>
        [...document.body.querySelectorAll('*')].filter((element) => {
          if (element.closest('.document-studio')) return false;
          if (element.contains(document.querySelector('.document-studio'))) return false;
          const box = element.getBoundingClientRect();
          return getComputedStyle(element).display !== 'none' && box.width * box.height > 0;
        }).length,
    );
    expect(shown, 'elements printed beside the studio').toBe(0);
  });
});

test.describe('document studio: banners on a phone, tables in tables', () => {
  test("a banner's text keeps its width, and the versions under it can be gone back to", async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    const { diaryId, fileId } = await changedInDiary(page);
    await writeOver(page, diaryId, fileId, 'journal.md', '# Journal\n\nfrom another device\n');
    await page.getByTestId('studio-save').click();
    const stale = page.getByTestId('studio-stale');
    await expect(stale).toBeVisible();
    // The buttons go under the text, which keeps the line's width.
    const text = await stale.locator('p').boundingBox();
    const button = await page.getByTestId('studio-stale-reload').boundingBox();
    expect(text?.width ?? 0).toBeGreaterThan(300);
    expect(button?.y ?? 0).toBeGreaterThan((text?.y ?? 0) + (text?.height ?? 0) - 1);
    await panel(page, 'versions');
    const list = page.getByTestId('file-versions-list');
    await expect(list).toBeVisible();
    expect((await list.locator('..').boundingBox())?.height ?? 0).toBeGreaterThan(120);
    await page.locator('[data-version="1"]').getByTestId('file-version-restore').click();
    await expect(page.getByRole('alertdialog')).toContainText('Restore this version?');
  });

  test('a table in a cell is drawn in that cell, among its paragraphs', async ({ page }) => {
    const { workspaceId, boardId } = await boot(page);
    const p = (text: string): string => `<w:p><w:r><w:t>${text}</w:t></w:r></w:p>`;
    const inner = `<w:tbl><w:tr><w:tc>${p('nested')}</w:tc></w:tr></w:tbl>`;
    const outer = `<w:tbl><w:tr><w:tc>${p('before')}${inner}${p('after')}</w:tc><w:tc>${p('beside')}</w:tc></w:tr></w:tbl>`;
    const fileId = await upload(
      page,
      boardId,
      'nested.docx',
      wordDocumentOf(`${outer}${p('below')}`),
    );
    await openAt(page, studioPath(workspaceId, boardId, fileId));
    await expect(page.getByTestId('studio-table')).toHaveCount(2);
    const cell = page
      .getByTestId('studio-table')
      .first()
      .locator(':scope > tbody > tr > td')
      .first();
    await expect(cell.getByTestId('studio-table')).toHaveCount(1);
    const values = await cell
      .locator('textarea[data-studio-block]')
      .evaluateAll((all) => all.map((one) => (one as HTMLTextAreaElement).value));
    expect(values).toEqual(['before', 'nested', 'after']);
  });
});

test.describe('document studio: Back from one address of it to another', () => {
  test("lands on the address before, kept, and Back is the studio's there again", async ({
    page,
  }) => {
    const { workspaceId, boardId } = await boot(page);
    const a = await upload(page, boardId, 'back-a.md', '# A\n');
    const b = await upload(page, boardId, 'back-b.md', '# B\n');
    // B's address after A's, as a link in the app goes: an entry of its own (a tab's replaces it).
    await openAt(page, studioPath(workspaceId, boardId, a));
    await goInside(page, studioPath(workspaceId, boardId, b));
    await expect(page.getByTestId('studio-title')).toHaveText('back-b.md');
    await page.getByTestId('studio-mode-edit').click();
    await page.getByTestId('studio-text-field').fill('# B\n\nkept\n');
    // Back over changes kept as a draft: one step, to the address before.
    await page.goBack();
    await expect(page.getByTestId('studio-title')).toHaveText('back-a.md');
    await expect(tabs(page)).toHaveCount(2);
    // There Back takes the picker away, and nothing more.
    await page.getByTestId('studio-open').click();
    await expect(page.getByTestId('studio-open-file').first()).toBeVisible();
    await page.goBack();
    await expect(page.getByTestId('studio-open-file')).toHaveCount(0);
    await expect(page.getByTestId('studio-title')).toHaveText('back-a.md');
    // And it asks before changes no draft could be kept of are lost.
    await page.getByTestId('studio-mode-edit').click();
    await refuseDrafts(page);
    await typeThenBack(page, 'browser', '# A\n\nnot kept\n');
    await expect(asked(page)).toContainText('Leave without saving?');
  });
});

/**
 * Uploads a file into a container, as the reader, through the preview's
 * backend; says the identifier it was given. The container is the one in
 * `path` (`/containers/{id}/`): by default the address shown, the studio's.
 */
function uploadThroughApi(
  page: Page,
  name: string,
  bytes: Uint8Array,
  type: string,
  path = new URL(page.url()).pathname,
): Promise<string> {
  return page.evaluate(
    async ({ name, bytes, type, path }) => {
      interface Backend {
        upload(containerId: string, file: File): Promise<{ fileId: string }>;
      }
      const { backend } = (window as unknown as { fvociDev: { backend: Backend } }).fvociDev;
      const containerId = /\/containers\/([^/]+)\//.exec(path)?.[1] ?? '';
      const file = new File([new Uint8Array(bytes)], name, { type });
      const { fileId } = await backend.upload(decodeURIComponent(containerId), file);
      return fileId;
    },
    { name, bytes: [...bytes], type, path },
  );
}
