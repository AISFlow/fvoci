/**
 * Importing `.hwp`, `.hwpx`, and `.docx` files directly into editable wiki
 * pages in the in-memory world (verified in Chromium and WebKit, wide and 390px):
 * empty-wiki import button, sidebar header import button, row-menu child import,
 * inline 422 refusals, editing the imported body, and viewer permission boundaries.
 */
import { expect, test, type Page } from '@playwright/test';

import { openApp } from './shell.support.ts';
import {
  goInside,
  newWiki,
  ON_A_PAGE,
  pageAction,
  pageBody,
  pageTree,
  showTree,
  treeItem,
  treeShape,
  wikiBySomebodyElse,
  wikiPath,
} from './wiki.support.ts';

async function submitImport(
  page: Page,
  file: { name: string; mimeType: string; content: string },
  options: { title?: string; parentLabel?: string } = {},
): Promise<void> {
  const dialog = page.getByTestId('import-document-dialog');
  await expect(dialog).toBeVisible();
  await dialog.getByTestId('import-document-file').setInputFiles({
    name: file.name,
    mimeType: file.mimeType,
    buffer: Buffer.from(file.content, 'utf8'),
  });
  if (options.title !== undefined) {
    await dialog.getByTestId('import-document-title').fill(options.title);
  }
  if (options.parentLabel !== undefined) {
    await dialog.getByTestId('import-document-parent').selectOption({ label: options.parentLabel });
  }
  await dialog.getByTestId('import-document-submit').click();
}

test.describe('importing documents into wiki pages', () => {
  test('imports a .docx from an empty wiki, opens it for editing, and supports child import', async ({
    page,
  }) => {
    await openApp(page);
    await newWiki(page, 'Docs');

    // Empty wiki exposes the document-import action directly.
    await page.getByTestId('wiki-empty-import-document').click();
    await submitImport(page, {
      name: 'quarterly-plan.docx',
      mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
      content: [
        '# Quarterly Plan',
        'Structured body imported from Word.',
        'Owner | Deliverable',
        'Minji | Architecture spec',
      ].join('\n'),
    });

    await expect(page.getByTestId('import-document-dialog')).toHaveCount(0);
    await expect(page).toHaveURL(ON_A_PAGE);
    await expect(page.getByTestId('page-title')).toHaveValue('quarterly-plan');

    const body = pageBody(page);
    await expect(body.locator('h1')).toHaveText('Quarterly Plan');
    await expect(body).toContainText('Structured body imported from Word.');
    await expect(body.locator('table th')).toHaveText(['Owner', 'Deliverable']);
    await expect(body.locator('table td')).toHaveText(['Minji', 'Architecture spec']);

    // Imported page is immediately editable.
    await body.locator('p', { hasText: 'Structured body imported from Word.' }).click();
    await page.keyboard.type(' Edited live.');
    await expect(body).toContainText('Edited live.');

    // Import a child .hwpx under the root page via its row menu.
    await pageAction(page, 'quarterly-plan', 'import-child');
    await submitImport(
      page,
      {
        name: 'meeting-notes.hwpx',
        mimeType: 'application/hwp+zip',
        content: '## Follow-up\nAction items confirmed.',
      },
      { title: 'Meeting Notes' },
    );

    await expect(page.getByTestId('import-document-dialog')).toHaveCount(0);
    await expect(page.getByTestId('page-title')).toHaveValue('Meeting Notes');
    await expect(pageBody(page).locator('h2')).toHaveText('Follow-up');

    await showTree(page);
    expect(await treeShape(page)).toEqual(['quarterly-plan', '  Meeting Notes']);
  });

  test('shows clear inline 422 errors for encrypted, corrupt, and unsupported files', async ({
    page,
  }) => {
    await openApp(page);
    await newWiki(page, 'Errors');

    await showTree(page);
    await pageTree(page).getByTestId('import-document-page').click();
    const dialog = page.getByTestId('import-document-dialog');

    await submitImport(page, {
      name: 'locked.hwp',
      mimeType: 'application/x-hwp',
      content: 'ENCRYPTED:secret',
    });
    await expect(dialog.getByTestId('import-document-error')).toContainText('password-protected');

    await submitImport(page, {
      name: 'broken.docx',
      mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
      content: 'CORRUPT:truncated',
    });
    await expect(dialog.getByTestId('import-document-error')).toContainText('corrupt');

    await submitImport(page, {
      name: 'plain.txt',
      mimeType: 'text/plain',
      content: 'Not a document file',
    });
    await expect(dialog.getByTestId('import-document-error')).toContainText(
      '.hwp, .hwpx, or .docx',
    );

    // No orphan pages were created by refused uploads.
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog).toHaveCount(0);
    await expect(page.getByTestId('wiki-empty')).toBeVisible();
  });

  test('hides document import actions from viewers', async ({ page }) => {
    await openApp(page);
    const { wikiId } = await wikiBySomebodyElse(page, {
      title: 'Read-only wiki',
      visibility: 'private',
      page: 'Overview',
      readerRole: 'viewer',
    });
    await goInside(page, wikiPath(wikiId));
    await expect(page.getByTestId('wiki-screen')).toBeVisible();

    await showTree(page);
    await expect(pageTree(page).getByTestId('import-document-page')).toHaveCount(0);
    await expect(page.getByTestId('wiki-empty-import-document')).toHaveCount(0);
  });

  test('imports an .hwp document from the narrow 390px page-tree drawer', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openApp(page);
    await newWiki(page, 'Mobile Wiki');

    await showTree(page);
    await pageTree(page).getByTestId('import-document-page').click();
    await submitImport(
      page,
      {
        name: 'mobile-report.hwp',
        mimeType: 'application/x-hwp',
        content: '# Mobile Brief\nField notes ready.',
      },
      { title: 'Mobile Brief' },
    );

    await expect(page.getByTestId('import-document-dialog')).toHaveCount(0);
    await expect(page.getByTestId('page-title')).toHaveValue('Mobile Brief');
    await expect(pageBody(page).locator('h1')).toHaveText('Mobile Brief');
    await showTree(page);
    await expect(treeItem(page, 'Mobile Brief')).toBeVisible();
  });
});
