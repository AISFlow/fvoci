/**
 * What the tests of the document studio share: the preview's reader,
 * workspace and board, files put in a container through its backend, the
 * studio opened at a file's address, and a diary's file changed in it.
 */
import { expect, type Locator, type Page } from '@playwright/test';

import { ON_A_DAY, switchTo } from './diary.support.ts';
import { openApp, showSidebar, sidebar } from './shell.support.ts';
import { goInside } from './wiki.support.ts';

export const DRAFTS = 'fvoci:studio-draft:';
export const TYPED = '# Journal\n\nTyped and not saved.\n';

export const studio = (page: Page): Locator => page.getByTestId('document-studio');
export const asked = (page: Page): Locator => page.getByRole('alertdialog');
export const fields = (page: Page): Locator => page.locator('textarea[data-studio-block]');

export interface Dev {
  backend: {
    userId: string;
    workspaces(): Promise<{ id: string }[]>;
    boards(workspaceId: string): Promise<{ id: string; title: string }[]>;
    upload(containerId: string, file: File): Promise<{ fileId: string }>;
    card(boardId: string, cardId: string): Promise<unknown>;
    failNext(method: string, error: unknown): void;
    fileVersions: {
      add(containerId: string, fileId: string, base: number, upload: unknown): Promise<unknown>;
      list(containerId: string, fileId: string): Promise<unknown[]>;
      listFiles(containerId: string): Promise<{ name: string }[]>;
    };
  };
}

/** The reader, the workspace and the board of tasks of the preview, the app on that board. */
export async function boot(
  page: Page,
  search = '',
): Promise<{ workspaceId: string; boardId: string }> {
  await page.goto(`/${search}`);
  await expect(page.getByTestId('board-page')).toBeVisible();
  return page.evaluate(async () => {
    const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
    const [workspace] = await backend.workspaces();
    const boards = await backend.boards(workspace?.id ?? '');
    const board = boards.find((each) => each.title.startsWith('Project schedule'));
    return { workspaceId: workspace?.id ?? '', boardId: board?.id ?? '' };
  });
}

/** Puts a file in a container through the preview's backend; its identifier. */
export function upload(page: Page, containerId: string, name: string, bytes: Uint8Array | string) {
  const data = typeof bytes === 'string' ? [...new TextEncoder().encode(bytes)] : [...bytes];
  return page.evaluate(
    async ({ containerId, name, data }) => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      const { fileId } = await backend.upload(containerId, new File([new Uint8Array(data)], name));
      return fileId;
    },
    { containerId, name, data },
  );
}

/** Another writer saves a version of the file over version 1. */
export function writeOver(
  page: Page,
  containerId: string,
  fileId: string,
  name: string,
  text: string,
) {
  return page.evaluate(
    async ({ containerId, fileId, name, text }) => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      const uploaded = await backend.upload(containerId, new File([text], name));
      await backend.fileVersions.add(containerId, fileId, 1, uploaded);
    },
    { containerId, fileId, name, text },
  );
}

export const studioPath = (workspaceId: string, containerId: string, fileId: string): string =>
  `/w/${workspaceId}/containers/${containerId}/files/${fileId}/studio`;

export async function openStudio(page: Page, path: string): Promise<void> {
  await goInside(page, path);
  await expect(studio(page)).toHaveAttribute('data-status', 'ready');
}

export const studioKeys = (
  page: Page,
  storage: 'localStorage' | 'sessionStorage',
): Promise<string[]> =>
  page.evaluate(
    (storage) => Object.keys(window[storage]).filter((key) => key.startsWith('fvoci:studio-')),
    storage,
  );

/** A text file of the reader's diary open in the studio, changed: no draft is kept of it. */
export async function changedInDiary(
  page: Page,
): Promise<{ workspaceId: string; diaryId: string; fileId: string }> {
  await openApp(page);
  await switchTo(page, 'My space');
  await showSidebar(page);
  await sidebar(page).getByTestId('open-diary').click();
  await expect(page).toHaveURL(ON_A_DAY);
  const [, diaryId = ''] = ON_A_DAY.exec(page.url()) ?? [];
  const workspaceId = new URL(page.url()).pathname.split('/')[2] ?? '';
  const fileId = await upload(page, diaryId, 'journal.md', '# Journal\n\nfirst\n');
  await openStudio(page, studioPath(workspaceId, diaryId, fileId));
  await expect(page.getByTestId('studio-no-drafts')).toBeVisible();
  await page.getByTestId('studio-mode-edit').click();
  await page.getByTestId('studio-text-field').fill(TYPED);
  await expect(page.getByTestId('studio-tab').first()).toHaveAttribute('data-dirty', 'true');
  return { workspaceId, diaryId, fileId };
}

/** The dialogs open over the page. */
export const openDialogs = (page: Page): Promise<number> =>
  page.locator('[role="dialog"]:visible, [role="alertdialog"]:visible').count();

/** Opens the panel, if it is not open, on one of its tabs. */
export async function panel(page: Page, tab: 'outline' | 'versions'): Promise<void> {
  const toggle = page.getByTestId('studio-inspector-toggle');
  if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
  await page.getByTestId(`studio-inspector-${tab}`).click();
}

/** How many versions the file has, as the backend keeps them. */
export const versionsOf = (page: Page, containerId: string, fileId: string): Promise<number> =>
  page.evaluate(
    async ({ containerId, fileId }) => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      return (await backend.fileVersions.list(containerId, fileId)).length;
    },
    { containerId, fileId },
  );

/**
 * Types into the text file shown (`text`, or one key more where none is given) and goes Back a
 * frame later, by the header's button or the browser's: well inside the draft's 500 ms.
 */
export function typeThenBack(page: Page, back: 'header' | 'browser', text?: string): Promise<void> {
  return page.evaluate(
    async ({ back, text }) => {
      const field = document.querySelector<HTMLTextAreaElement>(
        '[data-testid="studio-text-field"]',
      );
      if (!field) throw new Error('no text field');
      field.value = text ?? `${field.value}x`;
      field.dispatchEvent(new Event('input', { bubbles: true }));
      await new Promise(requestAnimationFrame);
      if (back === 'browser') history.back();
      else document.querySelector<HTMLElement>('[data-testid="studio-back"]')?.click();
    },
    { back, text },
  );
}

/** A storage that is full: every draft the studio keeps is refused from now on. */
export function refuseDrafts(page: Page): Promise<void> {
  return page.evaluate((prefix) => {
    const { setItem } = Object.getOwnPropertyDescriptors(Storage.prototype);
    Storage.prototype.setItem = function (this: Storage, key: string, value: string) {
      if (key.startsWith(prefix)) throw new DOMException('full', 'QuotaExceededError');
      (setItem.value as (key: string, value: string) => void).call(this, key, value);
    };
  }, DRAFTS);
}
