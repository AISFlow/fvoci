/**
 * Live end-to-end tests of document-to-wiki-page import against the real Rust
 * server: synthetic `.docx`, `.hwpx`, and `.hwp` files (with Korean paragraphs
 * and tables) become editable wiki pages that survive reload, while real
 * password-protected `.hwp`/`.hwpx` and corrupt files return 422 inline errors.
 */
import { expect, test, type Page } from '@playwright/test';

import {
  HWP_TEXT,
  koreanHwp,
  koreanHwpx,
  lockedHwp,
  lockedHwpx,
} from '../tests/support/hwp-files.ts';
import { DOCX_TEXT, koreanDocx } from '../tests/support/viewer-files.ts';

import {
  newWiki,
  ON_A_PAGE,
  pageAction,
  pageBody,
  pageTree,
  showTree,
  treeShape,
  wikiPlaceOf,
} from '../e2e/wiki.support.ts';

import {
  makeBoard,
  person,
  register,
  type Schemas,
  signedIn,
  signInOnPage,
  watchErrors,
} from './support.ts';

test.use({ locale: 'en-US' });

async function uploadInDialog(
  page: Page,
  file: { name: string; mimeType: string; buffer: Buffer },
  title?: string,
): Promise<void> {
  const dialog = page.getByTestId('import-document-dialog');
  await expect(dialog).toBeVisible();
  await dialog.getByTestId('import-document-file').setInputFiles(file);
  if (title !== undefined) {
    await dialog.getByTestId('import-document-title').fill(title);
  }
  await dialog.getByTestId('import-document-submit').click();
}

test('imports real .docx, .hwpx, and .hwp documents into editable wiki pages and refuses encrypted/corrupt files', async ({
  page,
  baseURL,
}) => {
  const base = baseURL ?? '';
  const owner = person('doc-importer');
  await register(base, owner);
  const api = await signedIn(base, owner);
  const { workspaceId } = await makeBoard(api, { title: 'Anchor Board' });

  const errors = watchErrors(page);
  await page.goto('/');
  await signInOnPage(page, owner);
  const wikiId = await newWiki(page, 'Imported Docs');

  // 1. Import synthetic .docx from the empty wiki state.
  await page.getByTestId('wiki-empty-import-document').click();
  await uploadInDialog(page, {
    name: '회의록-word.docx',
    mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    buffer: koreanDocx(),
  });
  await expect(page.getByTestId('import-document-dialog')).toHaveCount(0);
  await expect(page).toHaveURL(ON_A_PAGE);
  await expect(page.getByTestId('page-title')).toHaveValue('회의록-word');

  const docxBody = pageBody(page);
  await expect(docxBody).toContainText(DOCX_TEXT.title);
  await expect(docxBody).toContainText(DOCX_TEXT.body);
  await expect(docxBody.locator('table')).toBeVisible();
  for (const cell of DOCX_TEXT.cells) {
    await expect(docxBody.locator('table')).toContainText(cell);
  }
  await expect(docxBody).not.toContainText(DOCX_TEXT.header);

  // Edit the imported page and confirm the edit persists across a reload.
  await expect(page.getByTestId('page-body')).toHaveAttribute('data-editor', 'ready');
  await docxBody.locator('p', { hasText: DOCX_TEXT.body }).click();
  await page.keyboard.type(' (검토 완료)');
  await expect(docxBody).toContainText('(검토 완료)');
  const { pageId: docxPageId } = wikiPlaceOf(page.url());
  await expect
    .poll(async () => {
      const stored = (await (
        await api.get(`/api/v1/w/${workspaceId}/wikis/${wikiId}/pages/${docxPageId}`)
      ).json()) as Schemas['Page'];
      return JSON.stringify(stored.body);
    })
    .toContain('(검토 완료)');
  await page.reload();
  await expect(pageBody(page)).toContainText('(검토 완료)');

  // 2. Import real @rhwp/core .hwpx as a child of the Word page.
  await pageAction(page, '회의록-word', 'import-child');
  await uploadInDialog(
    page,
    {
      name: '회의록-hwpx.hwpx',
      mimeType: 'application/hwp+zip',
      buffer: koreanHwpx(),
    },
    'HWPX 회의록',
  );
  await expect(page.getByTestId('import-document-dialog')).toHaveCount(0);
  await expect(page.getByTestId('page-title')).toHaveValue('HWPX 회의록');
  const hwpxBody = pageBody(page);
  await expect(hwpxBody).toContainText(HWP_TEXT.title);
  await expect(hwpxBody).toContainText(HWP_TEXT.body);
  await expect(hwpxBody.locator('table')).toBeVisible();
  for (const cell of HWP_TEXT.cells) {
    await expect(hwpxBody.locator('table')).toContainText(cell);
  }
  await expect(hwpxBody).not.toContainText(HWP_TEXT.header);

  // 3. Import real @rhwp/core .hwp from the tree header button.
  await showTree(page);
  await pageTree(page).getByTestId('import-document-page').click();
  await uploadInDialog(
    page,
    {
      name: '회의록-hwp.hwp',
      mimeType: 'application/x-hwp',
      buffer: koreanHwp(),
    },
    'HWP 회의록',
  );
  await expect(page.getByTestId('import-document-dialog')).toHaveCount(0);
  await expect(page.getByTestId('page-title')).toHaveValue('HWP 회의록');
  const hwpBody = pageBody(page);
  await expect(hwpBody).toContainText(HWP_TEXT.title);
  await expect(hwpBody).toContainText(HWP_TEXT.body);
  await expect(hwpBody.locator('table')).toBeVisible();
  for (const cell of HWP_TEXT.cells) {
    await expect(hwpBody.locator('table')).toContainText(cell);
  }
  await expect(hwpBody).not.toContainText(HWP_TEXT.header);

  await showTree(page);
  expect(await treeShape(page)).toEqual(['회의록-word', '  HWPX 회의록', 'HWP 회의록']);

  // 4. Encrypted .hwp, encrypted .hwpx, and corrupt .docx return 422 inline errors.
  await pageTree(page).getByTestId('import-document-page').click();
  const dialog = page.getByTestId('import-document-dialog');

  const lockedHwpRes = page.waitForResponse((res) => res.url().endsWith('/pages/import'));
  await uploadInDialog(page, {
    name: '암호.hwp',
    mimeType: 'application/x-hwp',
    buffer: lockedHwp(),
  });
  expect((await lockedHwpRes).status()).toBe(422);
  await expect(dialog.getByTestId('import-document-error')).toContainText('password-protected');

  const lockedHwpxRes = page.waitForResponse((res) => res.url().endsWith('/pages/import'));
  await uploadInDialog(page, {
    name: '암호.hwpx',
    mimeType: 'application/hwp+zip',
    buffer: lockedHwpx(),
  });
  expect((await lockedHwpxRes).status()).toBe(422);
  await expect(dialog.getByTestId('import-document-error')).toContainText('password-protected');

  const unsupportedRes = page.waitForResponse((res) => res.url().endsWith('/pages/import'));
  await uploadInDialog(page, {
    name: '메모.txt',
    mimeType: 'text/plain',
    buffer: Buffer.from('not-a-zip-or-docx', 'utf8'),
  });
  expect((await unsupportedRes).status()).toBe(422);
  await expect(dialog.getByTestId('import-document-error')).toContainText('.hwp, .hwpx, or .docx');

  const corruptRes = page.waitForResponse((res) => res.url().endsWith('/pages/import'));
  await uploadInDialog(page, {
    name: '손상.docx',
    mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    buffer: Buffer.concat([Buffer.from([0x50, 0x4b, 0x03, 0x04]), Buffer.from('truncated-zip')]),
  });
  expect((await corruptRes).status()).toBe(422);
  await expect(dialog.getByTestId('import-document-error')).toContainText('corrupt');

  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).toHaveCount(0);

  // Confirm tree still has only the 3 successfully imported pages.
  await showTree(page);
  expect(await treeShape(page)).toEqual(['회의록-word', '  HWPX 회의록', 'HWP 회의록']);

  expect(errors).toEqual([]);
  await api.dispose();
});
