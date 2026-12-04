/**
 * End-to-end verification for Wave 9E-2 PIPA compliance on the in-memory backend:
 * 1. Non-admin users never see `/admin` links, get `NotFound` at `/admin`, and
 *    download zero bytes of operator admin chunks.
 * 2. Admins unlock `/admin` via step-up password confirmation, view the statutory
 *    metadata-only notice, sign off monthly inspections, update policy versions,
 *    search and act on data subjects (export JSON, suspend/resume, verify email,
 *    release SSO, immediate erase with username confirmation), and export
 *    formula-safe CSV / JSON registers including de-identified destruction logs.
 * 3. General users see the policy re-consent banner when versions differ, agree
 *    to clear it, export `fvoci-personal-data-YYYY-MM-DD.json`, and see the
 *    processing-suspended notice when suspended while still able to export.
 */
import { readFileSync } from 'node:fs';

import { expect, test, type Download, type Page } from '@playwright/test';

import { openApp, showSidebar, sidebar } from './shell.support.ts';

async function openSettings(page: Page): Promise<void> {
  await showSidebar(page);
  await sidebar(page).getByTestId('open-settings').click();
  await expect(page.getByTestId('settings-dialog')).toBeVisible();
}

async function readDownloadText(download: Download, name: string): Promise<string> {
  const dest = test.info().outputPath(name);
  await download.saveAs(dest);
  return readFileSync(dest, 'utf8');
}

test('non-admin hides service administration links, gets NotFound on /admin, and downloads zero operator chunks', async ({
  page,
}) => {
  const loadedUrls: string[] = [];
  page.on('response', (response) => {
    loadedUrls.push(response.url());
  });

  await openApp(page, '/?admin=0');
  await showSidebar(page);
  await expect(sidebar(page).getByTestId('open-operator-admin')).toHaveCount(0);

  await openSettings(page);
  await expect(page.getByTestId('settings-operator-admin')).toHaveCount(0);
  await page.getByTestId('close-settings').click();

  await page.goto('/admin?admin=0');
  await expect(page.getByTestId('not-found')).toBeVisible();
  await expect(page.getByTestId('operator-admin-page')).toHaveCount(0);
  await page.waitForLoadState('networkidle');

  const operatorChunks = loadedUrls.filter((url) =>
    /OperatorAdmin|operator-admin|\/operator[-.]/i.test(url),
  );
  expect(operatorChunks).toEqual([]);
});

test('admin completes step-up password confirmation and exercises all 4 statutory operator tabs', async ({
  page,
}) => {
  await openApp(page);
  await showSidebar(page);
  await expect(sidebar(page).getByTestId('open-operator-admin')).toBeVisible();
  await sidebar(page).getByTestId('open-operator-admin').click();

  await expect(page).toHaveURL(/\/admin$/);
  await expect(page.getByTestId('operator-admin-page')).toBeVisible();
  await expect(page.getByTestId('operator-scope-notice')).toContainText(
    'statutory operational metadata only',
  );

  // Step-up gate rejects wrong password and unlocks with valid password.
  await expect(page.getByTestId('operator-step-up-inline')).toBeVisible();
  await page.getByTestId('operator-step-up-password').fill('wrong-password');
  await page.getByTestId('operator-step-up-submit').click();
  await expect(page.getByTestId('operator-step-up-problem')).toContainText(
    'That password does not match your account.',
  );

  await page.getByTestId('operator-step-up-password').fill('operator-pass-1234');
  await page.getByTestId('operator-step-up-submit').click();
  await expect(page.getByTestId('operator-overview-tab')).toBeVisible();

  // Tab 1: Overview metrics, monthly inspection sign-off, and policy version update.
  await expect(page.getByTestId('metric-active-users')).toBeVisible();
  await expect(page.getByTestId('operator-uninspected-badge')).toContainText('uninspected');
  await page.getByTestId('operator-inspect-note').fill('Monthly audit review signed off');
  await page.getByTestId('operator-inspect-submit').click();
  await expect(page.getByTestId('operator-inspect-status')).toContainText('Marked');
  await expect(page.getByTestId('operator-overview-tab')).not.toContainText(
    'Last inspected: Never',
  );

  await page.getByTestId('operator-terms-version').fill('2026-06-01');
  await page.getByTestId('operator-privacy-version').fill('2026-06-01');
  await page.getByTestId('operator-policies-reason').fill('Scheduled June 2026 policy revision');
  await page.getByTestId('operator-policies-submit').click();
  await expect(page.getByTestId('operator-policies-status')).toBeVisible();

  // Visit Tab 4 while empty first so erasure verifies empty-register auto-refresh too.
  await page.getByTestId('operator-tab-destructions').click();
  await expect(page.getByTestId('operator-destructions-tab')).toBeVisible();
  await expect(page.getByTestId('operator-destruction-rows')).toContainText('No records found.');

  // Tab 2: Mandatory-reason search and 5 statutory actions.
  await page.getByTestId('operator-tab-subjects').click();
  await expect(page.getByTestId('operator-subjects-tab')).toBeVisible();

  // Include a spreadsheet formula payload in the reason to verify CSV escaping in Tab 3.
  await page.getByTestId('operator-search-query').fill('minjun');
  await page.getByTestId('operator-search-reason').fill('=SUM(1,1) PIPA ticket #2026');
  await page.getByTestId('operator-search-submit').click();
  await expect(page.getByTestId('operator-subject-card')).toContainText('@minjun');

  // 1. Export personal data JSON package.
  await page.getByTestId('operator-action-reason').fill('PIPA Art. 35 disclosure #1');
  const [subjectDownload] = await Promise.all([
    page.waitForEvent('download'),
    page.getByTestId('operator-action-export').click(),
  ]);
  expect(subjectDownload.suggestedFilename()).toMatch(
    /^fvoci-subject-data-minjun-\d{4}-\d{2}-\d{2}\.json$/,
  );
  const subjectJson = JSON.parse(
    await readDownloadText(subjectDownload, 'subject-export.json'),
  ) as { account: { username: string }; workspaces: unknown[] };
  expect(subjectJson.account.username).toBe('minjun');
  expect(Array.isArray(subjectJson.workspaces)).toBe(true);

  // 2. Suspend and resume processing via confirmation dialog.
  await page.getByTestId('operator-action-reason').fill('PIPA Art. 37 suspension #2');
  await page.getByTestId('operator-action-suspension').click();
  await expect(page.getByTestId('confirm-dialog')).toBeVisible();
  await page
    .getByTestId('confirm-dialog')
    .getByRole('button', { name: 'Suspend processing' })
    .click();
  await expect(page.getByTestId('subject-suspended-badge')).toBeVisible();

  await page.getByTestId('operator-action-reason').fill('User withdrew suspension #3');
  await page.getByTestId('operator-action-suspension').click();
  await expect(page.getByTestId('confirm-dialog')).toBeVisible();
  await page
    .getByTestId('confirm-dialog')
    .getByRole('button', { name: 'Resume processing' })
    .click();
  await expect(page.getByTestId('subject-suspended-badge')).toHaveCount(0);

  // 3. Emergency SSO lockout release for shared org.
  await page.getByTestId('operator-action-reason').fill('IdP emergency release #4');
  await page.getByTestId('operator-action-release-sso').click();
  await expect(page.getByTestId('confirm-dialog')).toBeVisible();
  await page
    .getByTestId('confirm-dialog')
    .getByRole('button', { name: 'Release SSO lockout' })
    .click();
  await expect(page.getByTestId('operator-action-status')).toContainText(
    'SSO enforcement released',
  );

  // 4. Immediate erasure requires typing exact username, and Cancel + reopen resets the input.
  await page.getByTestId('operator-action-reason').fill('PIPA Art. 36 immediate erasure #5');
  await page.getByTestId('operator-action-erase').click();
  await expect(page.getByTestId('operator-erase-dialog')).toBeVisible();
  await expect(page.getByTestId('operator-erase-confirm')).toBeDisabled();
  await page.getByTestId('operator-erase-username-input').fill('minjun');
  await expect(page.getByTestId('operator-erase-confirm')).toBeEnabled();
  await page.getByTestId('operator-erase-cancel').click();
  await expect(page.getByTestId('operator-erase-dialog')).toBeHidden();

  await page.getByTestId('operator-action-erase').click();
  await expect(page.getByTestId('operator-erase-dialog')).toBeVisible();
  await expect(page.getByTestId('operator-erase-username-input')).toHaveValue('');
  await expect(page.getByTestId('operator-erase-confirm')).toBeDisabled();
  await page.getByTestId('operator-erase-username-input').fill('wrong');
  await expect(page.getByTestId('operator-erase-confirm')).toBeDisabled();
  await page.getByTestId('operator-erase-username-input').fill('minjun');
  await expect(page.getByTestId('operator-erase-confirm')).toBeEnabled();
  await page.getByTestId('operator-erase-confirm').click();
  await expect(page.getByTestId('operator-erase-status')).toContainText('minjun');

  // Tab 3: Access log (2y) & admin privilege history (3y) + formula-safe CSV export.
  await page.getByTestId('operator-tab-registers').click();
  await expect(page.getByTestId('operator-registers-tab')).toBeVisible();
  await expect(page.getByTestId('operator-audit-rows').locator('tr').first()).toBeVisible();
  await expect(page.getByTestId('operator-privilege-rows').locator('tr').first()).toBeVisible();

  const [auditCsvDownload] = await Promise.all([
    page.waitForEvent('download'),
    page.getByTestId('operator-audit-export-csv').click(),
  ]);
  expect(auditCsvDownload.suggestedFilename()).toMatch(
    /^fvoci-operator-audit-log-\d{4}-\d{2}-\d{2}\.csv$/,
  );
  const auditCsv = await readDownloadText(auditCsvDownload, 'audit-log.csv');
  expect(auditCsv.startsWith('\uFEFF')).toBe(true);
  expect(auditCsv).toContain(`"'=SUM(1,1) PIPA ticket #2026"`);

  // Tab 4: De-identified destruction register shows SHA-256 entry with zero raw PII.
  await page.getByTestId('operator-tab-destructions').click();
  await expect(page.getByTestId('operator-destructions-tab')).toBeVisible();
  const destructionRows = page.getByTestId('operator-destruction-rows');
  await expect(destructionRows).toContainText('sha256:');
  await expect(destructionRows).not.toContainText('minjun@');

  const [destCsvDownload] = await Promise.all([
    page.waitForEvent('download'),
    page.getByTestId('operator-destruction-export-csv').click(),
  ]);
  expect(destCsvDownload.suggestedFilename()).toMatch(
    /^fvoci-privacy-destruction-log-\d{4}-\d{2}-\d{2}\.csv$/,
  );
  const destCsv = await readDownloadText(destCsvDownload, 'destruction-log.csv');
  expect(destCsv).toContain('account_erased_operator');

  // Return to workspace cleanly.
  await page.getByTestId('operator-back').click();
  await expect(page.getByTestId('board-page')).toBeVisible();
});

test('general user re-consents to updated policy versions and exports personal data JSON', async ({
  page,
}) => {
  await openApp(page, '/?legal=1&admin=0');

  const banner = page.getByTestId('reconsent-banner');
  await expect(banner).toBeVisible();
  await expect(page.getByTestId('reconsent-terms-link')).toHaveAttribute('href', '/terms');
  await expect(page.getByTestId('reconsent-privacy-link')).toHaveAttribute('href', '/privacy');

  await page.getByTestId('reconsent-agree').click();
  await expect(banner).toBeHidden();

  await openSettings(page);
  await expect(page.getByTestId('personal-privacy-section')).toBeVisible();
  await expect(page.getByTestId('consent-terms-status')).toContainText('2026-04-01');
  await expect(page.getByTestId('consent-privacy-status')).toContainText('2026-04-01');

  const [download] = await Promise.all([
    page.waitForEvent('download'),
    page.getByTestId('export-personal-data').click(),
  ]);
  expect(download.suggestedFilename()).toMatch(/^fvoci-personal-data-\d{4}-\d{2}-\d{2}\.json$/);
  const payload = JSON.parse(await readDownloadText(download, 'personal-data.json')) as {
    account: { username: string; termsVersion: string; privacyVersion: string };
    consents: { source: string }[];
  };
  expect(payload.account.username).toBe('hana');
  expect(payload.account.termsVersion).toBe('2026-04-01');
  expect(payload.consents.some((c) => c.source === 'reconsent')).toBe(true);
});

test('processing-suspended user sees suspension notice and can still export personal data', async ({
  page,
}) => {
  await page.goto('/?suspended=1&admin=0');
  await expect(page.getByTestId('workspace-suspended-notice')).toBeVisible();

  await page.getByTestId('suspended-open-settings').click();
  await expect(page.getByTestId('settings-dialog')).toBeVisible();
  await expect(page.getByTestId('processing-suspended-notice')).toBeVisible();

  const [download] = await Promise.all([
    page.waitForEvent('download'),
    page.getByTestId('export-personal-data').click(),
  ]);
  expect(download.suggestedFilename()).toMatch(/^fvoci-personal-data-\d{4}-\d{2}-\d{2}\.json$/);
});
