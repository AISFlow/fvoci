/**
 * "Back" over a dialog that asks before it closes (`close-guard.svelte.ts`),
 * in a real browser with its real history. The question has an entry of its
 * own over the dialog's: "back" on it answers as "Cancel" does, and the dialog
 * stays with what it holds. A plain "back" while the dialog holds something
 * asks too, its entry put back; "Close anyway" then takes both entries out.
 * The same goes for what a dialog asks before it does something, as taking a
 * member off a board: "back" takes the question back alone. On the in-memory
 * backend, at the three stages.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { WORKSPACE } from './address.ts';
import { openApp, pressInBar, showSidebar, sidebar, strip } from './shell.support.ts';
import { goInside } from './wiki.support.ts';

const settings = (page: Page): Locator => page.getByTestId('settings-dialog');
const question = (page: Page): Locator => page.getByRole('alertdialog');

/** How deep the history's current entry is among those that open things over the page. */
function overlayDepth(page: Page): Promise<number> {
  return page.evaluate(() => {
    const state: unknown = history.state;
    if (typeof state !== 'object' || state === null) return 0;
    const value = (state as Record<string, unknown>).fvociOverlay;
    return typeof value === 'number' ? value : 0;
  });
}

async function openSettings(page: Page): Promise<void> {
  if (await strip(page).isVisible()) {
    await strip(page).getByTestId('strip-open-settings').click();
  } else {
    await showSidebar(page);
    await sidebar(page).getByTestId('open-settings').click();
  }
  await expect(settings(page)).toBeVisible();
  await expect.poll(() => overlayDepth(page)).toBe(1);
}

/** Changes the title of the name, an edit that waits for "Save name"; what it was changed to. */
async function editName(page: Page): Promise<string> {
  const title = settings(page).getByTestId('name-title');
  await title.scrollIntoViewIfNeeded();
  const values = await title
    .locator('option')
    .evaluateAll((all) => all.map((one) => (one as HTMLOptionElement).value));
  const next = values.find((value) => value !== '') ?? '';
  await title.selectOption(next);
  return next;
}

test('"back" on the question takes back the closing alone: the settings stay, with the name', async ({
  page,
}) => {
  await openApp(page);
  await openSettings(page);
  const picked = await editName(page);
  await settings(page).getByTestId('close-settings').click();
  await expect(question(page)).toContainText('What you changed is not saved yet');
  await expect.poll(() => overlayDepth(page)).toBe(2);

  await page.goBack();
  await expect(question(page)).toBeHidden();
  await expect(settings(page)).toBeVisible();
  await expect(settings(page).getByTestId('name-title')).toHaveValue(picked);
  await expect.poll(() => overlayDepth(page)).toBe(1);

  // The closing asked for is forgotten: the dialog's button asks again, and stays.
  await settings(page).getByTestId('close-settings').click();
  await expect(question(page)).toBeVisible();
  await question(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(settings(page).getByTestId('name-title')).toHaveValue(picked);
});

test('a plain "back" asks; "Cancel" keeps the name, "Close anyway" leaves the history as it was', async ({
  page,
}) => {
  await openApp(page);
  const address = page.url();
  await openSettings(page);
  const picked = await editName(page);

  await page.goBack();
  await expect(question(page)).toBeVisible();
  await expect(settings(page)).toBeVisible();
  // The dialog's entry is put back, and the question's is over it.
  await expect.poll(() => overlayDepth(page)).toBe(2);
  await question(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(question(page)).toBeHidden();
  await expect(settings(page).getByTestId('name-title')).toHaveValue(picked);
  await expect.poll(() => overlayDepth(page)).toBe(1);

  await page.goBack();
  await expect(question(page)).toBeVisible();
  await question(page).getByRole('button', { name: 'Close anyway' }).click();
  await expect(settings(page)).toBeHidden();
  await expect(question(page)).toBeHidden();
  await expect.poll(() => overlayDepth(page)).toBe(0);
  expect(page.url()).toBe(address);
  await expect(page.getByTestId('board-page')).toBeVisible();

  // Opened again, it starts from what was saved, and nothing held, "back" closes it at once.
  await openSettings(page);
  await expect(settings(page).getByTestId('name-title')).not.toHaveValue(picked);
  await page.goBack();
  await expect(settings(page)).toBeHidden();
  await expect(question(page)).toBeHidden();
  expect(page.url()).toBe(address);
});

test('a course exam being written: "back" asks, and "back" again keeps what was typed', async ({
  page,
}) => {
  await openApp(page);
  const courseId = await page.evaluate(async (workspaceId) => {
    const { backend } = (
      window as unknown as {
        fvociDev: {
          backend: {
            course: {
              createCourse(
                id: string,
                draft: { title: string; visibility: 'open' | 'private' },
              ): Promise<{ id: string }>;
            };
          };
        };
      }
    ).fvociDev;
    return (await backend.course.createCourse(workspaceId, { title: 'Exams', visibility: 'open' }))
      .id;
  }, WORKSPACE);
  await goInside(page, `/w/${WORKSPACE}/courses/${courseId}`);
  await expect(page.getByTestId('course-screen')).toBeVisible();
  const opener = page.getByTestId('open-unit-tree');
  if ((await opener.isVisible()) && (await opener.getAttribute('aria-expanded')) === 'true') {
    await page.getByTestId('unit-tree-panel').press('Escape');
  }
  await pressInBar(page, 'add-exam');
  const dialog = page.getByTestId('course-exam-dialog');
  await expect(dialog).toBeVisible();
  await expect.poll(() => overlayDepth(page)).toBe(1);
  await dialog.getByTestId('exam-title-input').fill('Midterm');

  await page.goBack();
  await expect(question(page)).toBeVisible();
  await expect(dialog).toBeVisible();
  await page.goBack();
  await expect(question(page)).toBeHidden();
  await expect(dialog).toBeVisible();
  await expect(dialog.getByTestId('exam-title-input')).toHaveValue('Midterm');
  await expect.poll(() => overlayDepth(page)).toBe(1);
});

test('"back" on the question of taking a member off takes it back alone; the sharing dialog stays', async ({
  page,
}) => {
  await openApp(page);
  const address = page.url();
  await pressInBar(page, 'share');
  const dialog = page.getByTestId('share-dialog');
  await expect(dialog).toBeVisible();
  await expect.poll(() => overlayDepth(page)).toBe(1);
  const removes = dialog
    .getByTestId('share-members')
    .getByRole('button', { name: /^Remove / })
    .and(page.locator(':enabled'));
  await expect(removes.first()).toBeVisible();
  const members = await removes.count();

  await removes.first().click();
  await expect(question(page)).toContainText('from the members?');
  await expect.poll(() => overlayDepth(page)).toBe(2);
  await page.goBack();
  await expect(question(page)).toBeHidden();
  await expect(dialog).toBeVisible();
  await expect(removes).toHaveCount(members);
  await expect.poll(() => overlayDepth(page)).toBe(1);

  // The next "back" closes the dialog, and asks nothing on the way.
  await page.goBack();
  await expect(dialog).toBeHidden();
  await expect(question(page)).toBeHidden();
  await expect.poll(() => overlayDepth(page)).toBe(0);
  expect(page.url()).toBe(address);
});
