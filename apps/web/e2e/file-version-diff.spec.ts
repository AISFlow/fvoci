/**
 * End-to-end tests for file version text diff comparison:
 * - Attaching a Korean `.docx` v1 and uploading v2
 * - Opening the lazy-loaded diff dialog from the file versions panel
 * - Verifying added (`+`), removed (`-`), and context lines plus version switching
 * - Verifying binary files (`.pdf`) do not show the compare button
 * - Verifying zero horizontal overflow (`scrollWidth <= clientWidth`) at 390px mobile
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { koreanPdf, zip } from '../tests/support/viewer-files.ts';

import { boardPath } from './address.ts';

const DOCX_MIME = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
const PDF_MIME = 'application/pdf';
const W_NS = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const PACKAGE_RELS = 'http://schemas.openxmlformats.org/package/2006/relationships';

function simpleKoreanDocx(paragraphs: readonly string[]): Buffer {
  const paras = paragraphs
    .map((text) => `<w:p><w:r><w:t xml:space="preserve">${text}</w:t></w:r></w:p>`)
    .join('');
  const documentXml =
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
    `<w:document xmlns:w="${W_NS}"><w:body>${paras}</w:body></w:document>`;
  const typesXml =
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
    `<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">` +
    `<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>` +
    `<Default Extension="xml" ContentType="application/xml"/>` +
    `<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>` +
    `</Types>`;
  const relsXml =
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
    `<Relationships xmlns="${PACKAGE_RELS}">` +
    `<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>` +
    `</Relationships>`;
  return zip([
    { name: '[Content_Types].xml', data: Buffer.from(typesXml, 'utf8') },
    { name: '_rels/.rels', data: Buffer.from(relsXml, 'utf8') },
    { name: 'word/document.xml', data: Buffer.from(documentXml, 'utf8') },
  ]);
}

interface DevBackend {
  workspaces(): Promise<{ id: string }[]>;
  boards(workspaceId: string): Promise<{ id: string; title: string }[]>;
  views(boardId: string): Promise<{ id: string; title: string }[]>;
  cards(boardId: string): Promise<{ id: string; title: string }[]>;
}

async function openCard(page: Page): Promise<void> {
  await page.goto('/');
  await expect(page.getByTestId('board-page')).toBeVisible();
  const place = await page.evaluate(async () => {
    const { backend } = (window as unknown as { fvociDev: { backend: DevBackend } }).fvociDev;
    const [workspace] = await backend.workspaces();
    const boards = await backend.boards(workspace?.id ?? '');
    const board = boards.find((each) => each.title.startsWith('Project schedule'));
    if (!board) throw new Error('no board of tasks');
    const views = await backend.views(board.id);
    const card = (await backend.cards(board.id)).find(
      (each) => each.title === 'Design the screens',
    );
    if (!card) throw new Error('no card');
    const first = [...views].sort((a, b) => a.title.localeCompare(b.title))[0];
    return { boardId: board.id, viewId: first?.id ?? '', cardId: card.id };
  });
  await page.goto(boardPath(place.boardId, place.viewId, place.cardId));
  await expect(page.getByTestId('card-attachments')).toBeVisible();
}

async function openVersionsPanel(page: Page): Promise<Locator> {
  const panel = page.getByTestId('file-versions');
  if (!(await panel.isVisible())) await page.getByTestId('file-viewer-versions').click();
  await expect(page.getByTestId('file-versions-list')).toBeVisible();
  return panel;
}

/**
 * Waits for a newly uploaded version to appear in the versions panel.
 * On compact/mobile viewports, `onWritten` closes the panel once the new
 * version finishes writing, so this reopens it if needed until the row is shown.
 */
async function waitForVersionRow(page: Page, version: number): Promise<Locator> {
  const row = page
    .getByTestId('file-versions-list')
    .locator(`li[data-version="${String(version)}"]`);
  await expect
    .poll(async () => {
      const panel = page.getByTestId('file-versions');
      if (!(await panel.isVisible())) {
        await page.getByTestId('file-viewer-versions').click();
      }
      return await row.isVisible();
    })
    .toBe(true);
  return row;
}

test('compares two Korean DOCX versions with zero horizontal overflow at 390px', async ({
  page,
}) => {
  if (test.info().project.name === 'mobile') {
    await page.setViewportSize({ width: 390, height: 844 });
  }
  await openCard(page);

  const docxV1 = simpleKoreanDocx([
    '제1조 목적',
    '초판 계약 조건 안내 문단입니다.',
    '아주긴연속문자열_https://example.invalid/very-long-segment-to-verify-zero-overflow-on-390px-mobile-viewport',
    '공통 맺음말',
  ]);
  const docxV2 = simpleKoreanDocx([
    '제1조 목적',
    '개정된 계약 조건 상세 안내 문단입니다.',
    '새로 추가된 한국어 특약 조항입니다.',
    '아주긴연속문자열_https://example.invalid/very-long-segment-to-verify-zero-overflow-on-390px-mobile-viewport',
    '공통 맺음말',
  ]);

  await page.getByTestId('attach-input').setInputFiles({
    name: '계약서.docx',
    mimeType: DOCX_MIME,
    buffer: docxV1,
  });
  const row = page
    .getByTestId('card-attachments')
    .locator('[data-attachment]', { hasText: '계약서.docx' });
  await row.getByRole('link', { name: '계약서.docx' }).click();
  await expect(page.getByTestId('file-viewer')).toBeVisible();

  await openVersionsPanel(page);
  await page.getByTestId('file-version-input').setInputFiles({
    name: '계약서-v2.docx',
    mimeType: DOCX_MIME,
    buffer: docxV2,
  });

  const v2Row = await waitForVersionRow(page, 2);
  await v2Row.getByTestId('file-version-compare').click();

  const dialog = page.getByTestId('file-version-diff-dialog');
  await expect(dialog).toBeVisible();
  await expect(dialog.getByTestId('file-version-diff-hunks')).toBeVisible();

  const removed = dialog.locator('[data-diff-kind="removed"]');
  const added = dialog.locator('[data-diff-kind="added"]');
  await expect(removed).toContainText('초판 계약 조건 안내 문단입니다.');
  await expect(added).toHaveCount(2);
  await expect(added.nth(0)).toContainText('개정된 계약 조건 상세 안내 문단입니다.');
  await expect(added.nth(1)).toContainText('새로 추가된 한국어 특약 조항입니다.');
  await expect(dialog.getByTestId('file-version-diff-summary')).toContainText('+2');
  await expect(dialog.getByTestId('file-version-diff-summary')).toContainText('-1');

  // Verify zero horizontal overflow across page and dialog (especially on 390px mobile).
  const overflow = await page.evaluate(() => {
    const dialogEl = document.querySelector('[data-testid="file-version-diff-dialog"]');
    const bodyEl = document.querySelector('[data-testid="file-version-diff-body"]');
    return {
      docOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      dialogOverflow: dialogEl ? dialogEl.scrollWidth - dialogEl.clientWidth : 0,
      bodyOverflow: bodyEl ? bodyEl.scrollWidth - bodyEl.clientWidth : 0,
    };
  });
  expect(overflow.docOverflow).toBeLessThanOrEqual(0);
  expect(overflow.dialogOverflow).toBeLessThanOrEqual(0);
  expect(overflow.bodyOverflow).toBeLessThanOrEqual(0);

  // Switching both selects to the same version shows the empty-diff state cleanly.
  await dialog.getByTestId('file-version-diff-to').selectOption('1');
  await expect(dialog.getByTestId('file-version-diff-empty')).toBeVisible();

  await dialog.getByTestId('file-version-diff-close').click();
  await expect(dialog).toBeHidden();
});

test('does not show version compare button for PDF files', async ({ page }) => {
  if (test.info().project.name === 'mobile') {
    await page.setViewportSize({ width: 390, height: 844 });
  }
  await openCard(page);
  await page.getByTestId('attach-input').setInputFiles({
    name: '안내서.pdf',
    mimeType: PDF_MIME,
    buffer: koreanPdf(1),
  });
  const row = page
    .getByTestId('card-attachments')
    .locator('[data-attachment]', { hasText: '안내서.pdf' });
  await row.getByRole('link', { name: '안내서.pdf' }).click();
  await expect(page.getByTestId('file-viewer')).toHaveAttribute('data-status', 'shown');

  await openVersionsPanel(page);
  await page.getByTestId('file-version-input').setInputFiles({
    name: '안내서-v2.pdf',
    mimeType: PDF_MIME,
    buffer: koreanPdf(2),
  });
  await waitForVersionRow(page, 2);
  await expect(page.getByTestId('file-version-compare')).toHaveCount(0);
});
