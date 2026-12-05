/**
 * The address the yearly privacy notice (PIPA Article 20-2) links to,
 * `/?settings=privacy`, opens the account settings at their privacy part, where
 * the account's sources (Article 20) are told; once: the address forgets it, and
 * neither a reload nor the next opening comes back to it by itself.
 */
import { expect, test } from '@playwright/test';

import { openApp, showSidebar, sidebar } from './shell.support.ts';

test('the yearly notice’s link opens the settings at their privacy part, once', async ({
  page,
}) => {
  await openApp(page, '/?admin=0&settings=privacy');
  const dialog = page.getByTestId('settings-dialog');
  await expect(dialog).toBeVisible();
  const section = dialog.getByTestId('personal-privacy-section');
  await expect(section).toBeInViewport();
  await expect(section.getByTestId('collection-source')).toHaveCount(1);
  await expect(section.getByTestId('collection-source')).toHaveAttribute('data-kind', 'direct');
  await expect(section.getByTestId('collection-suspend-right')).toBeVisible();
  expect(new URL(page.url()).searchParams.has('settings')).toBe(false);

  await page.keyboard.press('Escape');
  await expect(dialog).toBeHidden();
  await page.reload();
  await expect(page.getByTestId('board-page')).toBeVisible();
  await expect(dialog).toBeHidden();

  await showSidebar(page);
  await sidebar(page).getByTestId('open-settings').click();
  await expect(dialog).toBeVisible();
  await expect(dialog.getByTestId('personal-privacy-section')).toBeVisible();
});
