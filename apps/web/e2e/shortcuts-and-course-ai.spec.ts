/**
 * End-to-end coverage for Wave 10A (`web-course-ai-shortcuts`):
 * 1. In-app keyboard shortcuts help (`ShortcutsDialog`): lazy chunk isolation
 *    on initial boot, intent prefetch on desktop hover, `?` outside fields,
 *    `Mod+/` anywhere, modal collision guard, Escape/close restoration, and
 *    mobile 390px `bar-menu` access.
 * 2. Course Unit AI assist (`CoursePage` + `CourseUnitContent` + `AiAssist`):
 *    streaming suggestion on a shared-workspace course unit, inserting at the
 *    end of the collaborative body, single-step Undo (`Mod+Z`), and complete
 *    absence on personal Diaries.
 */
import { expect, test, type Page } from '@playwright/test';

import { diaryPage, ON_A_DAY, switchTo } from './diary.support.ts';
import { primaryKey } from './keyboard.support.ts';
import { openApp, showSidebar, sidebar, topBar } from './shell.support.ts';

test.use({ locale: 'en-US' });

test.describe('keyboard shortcuts help dialog', () => {
  test('lazy-loads on demand, toggles via ? and Mod+/, avoids modal collisions, and works on desktop and mobile', async ({
    page,
  }) => {
    const requestedUrls: string[] = [];
    page.on('request', (req) => {
      requestedUrls.push(req.url());
    });

    await openApp(page);
    await expect(topBar(page).getByTestId('open-search')).toBeVisible();

    // ShortcutsDialogBody chunk must NOT be requested during initial boot / first board load.
    expect(requestedUrls.some((url) => url.includes('ShortcutsDialogBody'))).toBe(false);

    const dialog = page.getByTestId('shortcuts-dialog');
    const wide = await topBar(page).getByTestId('open-shortcuts').isVisible();

    if (wide) {
      // Desktop hover warms the lazy chunk without opening the dialog.
      await topBar(page).getByTestId('open-shortcuts').hover();
      await expect
        .poll(() => requestedUrls.some((url) => url.includes('ShortcutsDialogBody')))
        .toBe(true);
      await expect(dialog).toHaveCount(0);

      // Clicking the top-bar button opens the dialog with all 4 categories.
      await topBar(page).getByTestId('open-shortcuts').click();
      await expect(dialog).toBeVisible();
      await expect(dialog.getByTestId('shortcuts-category-global')).toBeVisible();
      await expect(dialog.getByTestId('shortcuts-category-board')).toBeVisible();
      await expect(dialog.getByTestId('shortcuts-category-editor')).toBeVisible();
      await expect(dialog.getByTestId('shortcuts-category-docs')).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(dialog).toHaveCount(0);
    } else if (await topBar(page).getByTestId('bar-menu').isVisible()) {
      // Mobile / narrow pane opens Shortcuts from `bar-menu` ("…") in full-screen frame.
      const barMenu = topBar(page).getByTestId('bar-menu');
      await barMenu.click();
      await page.getByRole('menu').locator('[data-action="shortcuts"]').click();
      await expect(dialog).toBeVisible();
      await expect(dialog.getByTestId('shortcuts-category-global')).toBeVisible();
      await expect(dialog.getByTestId('shortcuts-category-editor')).toBeVisible();
      await dialog.getByTestId('close-shortcuts').click();
      await expect(dialog).toHaveCount(0);
    } else {
      // Medium pane (`544px..703px`) opens Shortcuts from Settings without crowding TopBar.
      await showSidebar(page);
      await sidebar(page).getByTestId('open-settings').click();
      const settings = page.getByTestId('settings-dialog');
      await expect(settings).toBeVisible();
      await settings.getByTestId('settings-open-shortcuts').click();
      await expect(dialog).toBeVisible();
      await expect(dialog.getByTestId('shortcuts-category-global')).toBeVisible();
      await expect(dialog.getByTestId('shortcuts-category-editor')).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(dialog).toHaveCount(0);
    }

    // `?` inside an input field must NOT open ShortcutsDialog.
    const titleInput = topBar(page).getByTestId('board-title');
    if (await titleInput.isVisible()) {
      await titleInput.click();
      await page.keyboard.type('?');
      await expect(dialog).toHaveCount(0);
      await titleInput.press('Escape');
    }

    // `Mod+/` opens and toggles ShortcutsDialog even from inside an input field.
    if (await titleInput.isVisible()) {
      await titleInput.click();
    }
    const modSlash = await primaryKey(page, 'Slash');
    await page.keyboard.press(modSlash);
    await expect(dialog).toBeVisible();
    await page.keyboard.press(modSlash);
    await expect(dialog).toHaveCount(0);

    // `?` outside input fields toggles ShortcutsDialog open, and Escape closes it.
    await page.evaluate(() => {
      if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    });
    await page.keyboard.press('Shift+Slash');
    await expect(dialog).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(dialog).toHaveCount(0);

    // Modal collision guard: when SettingsDialog is open, `?` and `Mod+/` do not open ShortcutsDialog.
    await showSidebar(page);
    await sidebar(page).getByTestId('open-settings').click();
    await expect(page.getByTestId('settings-dialog')).toBeVisible();
    await page.keyboard.press(modSlash);
    await expect(dialog).toHaveCount(0);
    await page.keyboard.press('Shift+Slash');
    await expect(dialog).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('settings-dialog')).toHaveCount(0);
  });
});

async function openCourseWithAi(page: Page): Promise<void> {
  await openApp(page, '/?ai=1');
  await showSidebar(page);
  await sidebar(page).getByTestId('add-board').click();
  const picker = page.getByTestId('template-picker');
  await expect(picker).toBeVisible();
  await picker.getByTestId('new-title').fill('Rust Ownership Course');
  await picker.getByTestId('new-course').click();
  await expect(page.getByTestId('course-screen')).toBeVisible();
  await page.getByTestId('course-first-unit').click();
  await expect(page.getByTestId('unit-body')).toHaveAttribute('data-editor', 'ready');
}

test.describe('course unit AI assist and diary isolation', () => {
  test('streams AI suggestion on a course unit, inserts at end of body, undoes with Mod+Z, and never appears on personal Diary', async ({
    page,
  }) => {
    await openCourseWithAi(page);

    // Name the unit and write initial body text.
    const unitTitle = page.getByTestId('unit-title');
    await unitTitle.fill('Borrow Checker');
    await unitTitle.press('Enter');

    const body = page.getByTestId('unit-body').locator('[contenteditable]').first();
    await body.click();
    await page.keyboard.type('Original unit notes');
    await expect(body).toContainText('Original unit notes');

    // Open AI assistant on the course unit, generate checklist, and insert at end of body.
    await expect(page.getByTestId('ai-assist')).toBeVisible();
    await page.getByTestId('ai-assist').click();
    const panel = page.getByTestId('ai-assist-panel');
    await expect(panel).toBeVisible();
    await panel.getByTestId('ai-assist-checklist').click();
    await expect(panel.getByTestId('ai-assist-result')).toContainText('Borrow Checker 핵심 정리');
    await panel.getByTestId('ai-assist-insert').click();
    await expect(panel.getByRole('status')).toContainText('Added to the end of the body.');

    // Close popover and confirm inserted checklist item is in the unit body.
    await page.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
    await expect(body).toContainText('Original unit notes');
    await expect(body).toContainText('Borrow Checker 핵심 정리');
    await expect(page.getByTestId('unit-body').getByRole('checkbox')).toHaveCount(1);

    // Single Mod+Z inside the collaborative unit editor undoes the AI insertion.
    await body.locator('p').first().click();
    await page.keyboard.press(await primaryKey(page, 'z'));
    await expect(body).not.toContainText('Borrow Checker 핵심 정리');
    await expect(body).toContainText('Original unit notes');

    // Generate a self-check quiz on the course unit and insert collapsible `details` blocks.
    await page.getByTestId('ai-assist').click();
    await expect(panel).toBeVisible();
    const attachmentsToggle = panel.getByTestId('ai-assist-include-attachments');
    await expect(attachmentsToggle).toHaveAttribute('aria-checked', 'true');
    await panel.getByTestId('ai-assist-quiz').click();
    await expect(panel.getByTestId('ai-assist-result')).toContainText('Q1. Borrow Checker');
    await panel.getByTestId('ai-assist-insert').click();
    await expect(panel.getByRole('status')).toContainText('Added to the end of the body.');
    await page.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);

    const quizToggles = page.getByTestId('unit-body').locator('[data-details]');
    await expect(quizToggles).toHaveCount(3);
    await expect(quizToggles.first().locator('[data-details-summary]')).toContainText(
      'Q1. Borrow Checker',
    );
    const firstChevron = quizToggles.first().locator('button.doc-details-button');
    await expect(firstChevron).toHaveAttribute('aria-expanded', 'false');
    await firstChevron.click();
    await expect(firstChevron).toHaveAttribute('aria-expanded', 'true');
    await expect(quizToggles.first().locator('[data-details-content]')).toBeVisible();

    // Single Mod+Z removes all three quiz details blocks while keeping original notes.
    await body.locator('p').first().click();
    await page.keyboard.press(await primaryKey(page, 'z'));
    await expect(quizToggles).toHaveCount(0);
    await expect(body).toContainText('Original unit notes');

    // Switch to personal space ("My space") and open Diary -> AI assist must NEVER appear.
    await switchTo(page, 'My space');
    await showSidebar(page);
    await sidebar(page).getByTestId('open-diary').click();
    await expect(page).toHaveURL(ON_A_DAY);
    await expect(diaryPage(page)).toBeVisible();
    await expect(page.getByTestId('ai-assist')).toHaveCount(0);
  });
});
