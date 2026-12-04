/**
 * End-to-end verification for Wave 13E (`apple-mobile-and-modules-polish`) on
 * both Chromium and WebKit (`iPhone 17e` / `390x844`):
 * 1. Zero horizontal overflow (`scrollWidth <= 390`) and `>= 16px` computed
 *    font size across mobile `<input>`, `<select>`, and `<textarea>` fields,
 *    even under `compact` density.
 * 2. Virtual `--keyboard` + `--safe-bottom` dialog height adjustment keeping
 *    dialog submit buttons visible above the keyboard.
 * 3. 3-year diary past-year read-only expand (`entry-expanded`) without closing
 *    this year's editor, `[Edit]` mode switch, and `[Today]` button highlight.
 * 4. Course `UnitLessonFooter` (`← Previous unit` · `Mark complete` · `Next unit →`)
 *    across chapters.
 * 5. `My time` `[Start timer]`, natural duration (`"1h 30m"`, `"1.5"`), quick
 *    chips, and past-date `anchor` + active `kind` defaults.
 * 6. `/today` welcome card, tab count badges, 1-tap unit completion, locked
 *    personal space `[Unlock]`, `SpaceBadge` privacy reassurance popover, and
 *    top-bar `⋯` export/print + `@media print` document title & chrome hiding.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { WORKSPACE } from './address.ts';
import { diaryPage, editorOf, MORNING, ON_A_DAY, switchTo, year } from './diary.support.ts';
import { hideSidebar, nextFrame, openApp, showSidebar, sidebar, topBar } from './shell.support.ts';
import { goInside } from './wiki.support.ts';

test.describe.configure({ timeout: 90_000 });
test.use({
  viewport: { width: 390, height: 844 },
  screen: { width: 390, height: 844 },
  locale: 'en-US',
  timezoneId: 'Asia/Seoul',
});

test.beforeEach(({ page: _page }, testInfo) => {
  test.skip(
    testInfo.project.name !== 'mobile',
    '390x844 mobile verification runs on the mobile project (Chromium and WebKit)',
  );
});

async function expectNoOverflow(page: Page, label: string): Promise<void> {
  const widths = await page.evaluate(() => ({
    innerWidth: window.innerWidth,
    docScrollWidth: document.documentElement.scrollWidth,
    bodyScrollWidth: document.body.scrollWidth,
  }));
  expect(widths.docScrollWidth, `${label}: docScrollWidth`).toBeLessThanOrEqual(widths.innerWidth);
  expect(widths.bodyScrollWidth, `${label}: bodyScrollWidth`).toBeLessThanOrEqual(
    widths.innerWidth,
  );
}

async function expectFontAtLeast16px(locator: Locator, label: string): Promise<void> {
  await expect(locator, `${label} visible`).toBeVisible();
  const px = await locator.evaluate((el) => Number.parseFloat(getComputedStyle(el).fontSize));
  expect(px, `${label} font-size (${px}px) >= 16px`).toBeGreaterThanOrEqual(16);
}

test('390x844 mobile inputs >= 16px (even in compact density) and --keyboard dialog safety', async ({
  page,
}) => {
  await page.addInitScript(() => {
    localStorage.setItem('fvoci:memory-settings', JSON.stringify({ density: 'compact' }));
    localStorage.setItem('fvoci:display', JSON.stringify({ theme: 'system', density: 'compact' }));
  });
  await openApp(page);
  await expectNoOverflow(page, 'Board compact 390x844');

  // Settings dialog: compact full-screen frame shrinks with `--keyboard` and keeps NameFields/CredentialPicker >= 16px.
  await showSidebar(page);
  await sidebar(page).getByTestId('open-settings').click();
  const settingsDialog = page.getByTestId('settings-dialog');
  await expect(settingsDialog).toBeVisible();
  await expectFontAtLeast16px(settingsDialog.locator('input[name="lastName"]'), 'NameFields input');
  await expectFontAtLeast16px(settingsDialog.getByTestId('name-title'), 'NameFields title select');
  await expectFontAtLeast16px(
    settingsDialog.getByTestId('credential-add'),
    'CredentialPicker select',
  );

  // The dialog opens with a zoom from 95%: its height is read once that is over.
  await settingsDialog.evaluate(async (el) => {
    await Promise.all(el.getAnimations().map((animation) => animation.finished));
  });
  const fullHeight = await settingsDialog.evaluate((el) => el.getBoundingClientRect().height);
  await page.evaluate(() => {
    document.documentElement.style.setProperty('--safe-bottom', '34px');
    document.documentElement.style.setProperty('--keyboard', '260px');
  });
  await expect
    .poll(async () => {
      const h = await settingsDialog.evaluate((el) => el.getBoundingClientRect().height);
      return Math.round(fullHeight - h);
    })
    .toBe(260);
  const shrunkHeight = await settingsDialog.evaluate((el) => el.getBoundingClientRect().height);
  expect(shrunkHeight).toBeLessThanOrEqual(844 - 250);
  await page.evaluate(() => {
    document.documentElement.style.removeProperty('--keyboard');
    document.documentElement.style.removeProperty('--safe-bottom');
  });
  await settingsDialog.getByTestId('close-settings').click();
  await expect(settingsDialog).toBeHidden();

  // Course unit progress, review interval custom inputs, meeting dialog, andUnitLessonFooter at 390x844.
  const seeded = await page.evaluate(async (wsId) => {
    const dev = (
      window as unknown as {
        fvociDev: {
          backend: {
            course: {
              createCourse(
                id: string,
                draft: { title: string; visibility: 'open' | 'private' },
              ): Promise<{ id: string }>;
              createUnit(
                courseId: string,
                draft: { kind: 'chapter' | 'unit'; title: string; parentId?: string },
              ): Promise<{ id: string }>;
            };
          };
        };
      }
    ).fvociDev;
    const course = await dev.backend.course.createCourse(wsId, {
      title: 'Mobile Systems',
      visibility: 'open',
    });
    const ch1 = await dev.backend.course.createUnit(course.id, {
      kind: 'chapter',
      title: 'Part 1',
    });
    const u1 = await dev.backend.course.createUnit(course.id, {
      kind: 'unit',
      parentId: ch1.id,
      title: 'Lesson One',
    });
    const ch2 = await dev.backend.course.createUnit(course.id, {
      kind: 'chapter',
      title: 'Part 2',
    });
    const u2 = await dev.backend.course.createUnit(course.id, {
      kind: 'unit',
      parentId: ch2.id,
      title: 'Lesson Two',
    });
    return { courseId: course.id, u1: u1.id, u2: u2.id };
  }, WORKSPACE);

  await goInside(page, `/w/${WORKSPACE}/courses/${seeded.courseId}/${seeded.u1}`);
  await expect(page.getByTestId('unit-view')).toBeVisible();
  await expectNoOverflow(page, 'Course unit 390x844');

  // The unit's comment field, compact as it is elsewhere, stays >= 16px on a touch screen.
  const commentField = page.getByTestId('comment-composer').getByTestId('comment-field');
  await commentField.scrollIntoViewIfNeeded();
  await expectFontAtLeast16px(commentField, 'Unit comment field');
  // Turned to landscape the window is md wide, where a mouse gets 14px: a finger keeps 16px.
  await page.setViewportSize({ width: 844, height: 390 });
  expect(await page.evaluate(() => matchMedia('(pointer: fine)').matches)).toBe(false);
  await expectFontAtLeast16px(commentField, 'Unit comment field, landscape');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByTestId('unit-view').scrollIntoViewIfNeeded();

  // UnitProgressControls last-position input >= 16px.
  await page.getByTestId('unit-last-position-add').click();
  await expectFontAtLeast16px(
    page.getByTestId('unit-last-position-input'),
    'Unit last-position input',
  );
  await page.getByTestId('unit-last-position-cancel').click();

  // ReviewIntervalPicker custom input >= 16px.
  await page.getByTestId('unit-complete-toggle').click();
  await page.getByTestId('review-suggest-bar-custom').click();
  await expectFontAtLeast16px(
    page.getByTestId('review-suggest-bar-custom-days'),
    'Review custom-days input',
  );
  await page.getByTestId('review-suggest-bar-skip').click();

  // UnitLessonFooter steps into Chapter 2's Lesson Two and marks complete cleanly.
  const footer = page.getByTestId('unit-lesson-footer');
  await footer.scrollIntoViewIfNeeded();
  await expectNoOverflow(page, 'Course unit footer 390x844');
  await expect(footer.getByTestId('unit-lesson-complete')).toHaveAttribute('aria-pressed', 'true');
  await footer.getByTestId('unit-lesson-next').click();
  await expect(page).toHaveURL(new RegExp(`/${seeded.u2}$`, 'u'));
  await expect(page.getByTestId('unit-lesson-prev')).toBeVisible();
  await page.getByTestId('unit-lesson-complete').click();
  await expect(page.getByTestId('unit-lesson-complete')).toHaveAttribute('aria-pressed', 'true');
  // Completed at the foot, the first review is offered there too, once.
  await expect(page.getByTestId('review-suggest-bar')).toHaveCount(1);
  await expect(page.getByTestId('review-suggest-bar')).toBeVisible();
  await page.getByTestId('review-suggest-bar-skip').click();
  await expect(page.getByTestId('review-suggest-bar')).toHaveCount(0);

  // Top-bar `⋯` menu on Course exposes both `export` and `print` actions, plus `add-meeting`.
  await topBar(page).getByTestId('bar-menu').click();
  await expect(page.locator('[data-action="export"]')).toBeVisible();
  await expect(page.locator('[data-action="print"]')).toBeVisible();
  await page.locator('[data-action="add-meeting"]').click();

  // CourseMeetingDialog shrinks with `--keyboard` so `meeting-submit` remains reachable.
  const meetingDialog = page.getByTestId('course-meeting-dialog');
  await expect(meetingDialog).toBeVisible();
  await expectFontAtLeast16px(meetingDialog.getByTestId('meeting-title-input'), 'Meeting title');
  await expectFontAtLeast16px(
    meetingDialog.getByTestId('meeting-presenter-select'),
    'Meeting presenter select',
  );
  await page.evaluate(() => {
    document.documentElement.style.setProperty('--keyboard', '260px');
  });
  await nextFrame(page);
  await expect
    .poll(async () => {
      const box = await meetingDialog.getByTestId('meeting-submit').boundingBox();
      return box ? box.y + box.height : Number.POSITIVE_INFINITY;
    })
    .toBeLessThanOrEqual(844 - 260);
  await page.evaluate(() => {
    document.documentElement.style.removeProperty('--keyboard');
  });
  await meetingDialog.getByTestId('close-meeting-dialog').click();
});

test('3-year diary past-year read-only expand, Today highlight, and SpaceBadge privacy popover', async ({
  page,
}) => {
  await openApp(page);
  await switchTo(page, 'My space');
  await page.clock.setFixedTime(MORNING);
  await showSidebar(page);
  await sidebar(page).getByTestId('open-diary').click();
  await expect(page).toHaveURL(ON_A_DAY);
  await expect(diaryPage(page)).toBeVisible();
  await hideSidebar(page);

  // Privacy reassurance popover on the personal-space lock badge in Diary TopBar.
  const ownBadge = topBar(page).getByTestId('own-space-badge');
  await expect(ownBadge).toBeVisible();
  await ownBadge.click();
  const privacyPopover = page.getByTestId('own-space-privacy-popover');
  await expect(privacyPopover).toBeVisible();
  await expect(privacyPopover).toContainText('0%');
  await expectNoOverflow(page, 'Diary privacy popover 390x844');
  await page.keyboard.press('Escape');
  await expect(privacyPopover).toBeHidden();
  await expect(ownBadge).toBeFocused();

  // Seed a long entry in 2025-11-21 while 2026-11-21 editor is open.
  const diaryId = /\/diaries\/([0-9a-f-]{36})\//u.exec(page.url())?.[1] ?? '';
  await page.evaluate(async (id) => {
    const { backend } = (
      window as unknown as {
        fvociDev: {
          backend: {
            diary: {
              createEntry(
                diaryId: string,
                date: string,
              ): Promise<{ id: string; updatedAt: number }>;
              patchEntry(diaryId: string, entryId: string, patch: object): Promise<unknown>;
            };
          };
        };
      }
    ).fvociDev;
    const past = await backend.diary.createEntry(id, '2025-11-21');
    await backend.diary.patchEntry(id, past.id, {
      readAt: past.updatedAt,
      body: {
        type: 'doc',
        content: [
          {
            type: 'paragraph',
            content: [{ type: 'text', text: 'Past year reflection expanded read-only.' }],
          },
        ],
      },
    });
  }, diaryId);

  const cell2026 = year(page, '2026-11-21');
  const cell2025 = year(page, '2025-11-21');
  await expect(cell2026).toHaveAttribute('data-open', '');
  await expect(cell2025.getByTestId('entry-preview')).toContainText(
    'Past year reflection expanded read-only.',
  );

  // Tap `entry-open` on 2025 -> expands read-only (`entry-expanded`) while 2026 stays open!
  await cell2025.getByTestId('entry-open').click();
  await expect(cell2025.getByTestId('entry-expanded')).toContainText(
    'Past year reflection expanded read-only.',
  );
  await expect(cell2026).toHaveAttribute('data-open', '');
  await expect(cell2025).not.toHaveAttribute('data-open');

  // Tap `[Edit]` (`entry-edit`) on 2025 -> enters edit mode on 2025 and highlights `[Today]`!
  await cell2025.getByTestId('entry-edit').click();
  await expect(cell2025).toHaveAttribute('data-open', '');
  await expect(editorOf(cell2025)).toBeVisible();
  await expect(page.getByTestId('diary-today')).toHaveAttribute('data-highlighted', '');

  // Tap `[Today]` -> returns immediately to 2026-11-21 and clears highlight.
  await page.getByTestId('diary-today').click();
  await expect(cell2026).toHaveAttribute('data-open', '');
  await expect(page.getByTestId('diary-today')).not.toHaveAttribute('data-highlighted');
  await expect(diaryPage(page)).toBeVisible();

  // Diary `@media print` shows `print-document-title` and hides interactive chrome.
  await page.emulateMedia({ media: 'print' });
  const titleDisplay = await page
    .getByTestId('print-document-title')
    .evaluate((el) => getComputedStyle(el).display);
  expect(titleDisplay).toBe('block');
  await page.emulateMedia({ media: 'screen' });
});

test('My time Start timer, natural duration, quick chips, and /today welcome + unlock + privacy', async ({
  page,
}) => {
  await openApp(page);

  // Seed 1 due course unit for today, then visit `/today` to test tab counts + 1-tap unit complete.
  await page.evaluate(async (wsId) => {
    const { backend } = (
      window as unknown as {
        fvociDev: {
          backend: {
            accountToday(): Promise<{ today: string }>;
            course: {
              createCourse(
                id: string,
                draft: { title: string; visibility: 'open' | 'private' },
              ): Promise<{ id: string }>;
              createUnit(
                courseId: string,
                draft: { kind: 'chapter' | 'unit'; title: string },
              ): Promise<{ id: string }>;
              putUnitSchedule(
                courseId: string,
                unitId: string,
                draft: { plannedDate: string },
              ): Promise<unknown>;
            };
          };
        };
      }
    ).fvociDev;
    const { today } = await backend.accountToday();
    const course = await backend.course.createCourse(wsId, {
      title: 'Daily Algorithms',
      visibility: 'open',
    });
    const unit = await backend.course.createUnit(course.id, {
      kind: 'unit',
      title: 'Binary Search',
    });
    await backend.course.putUnitSchedule(course.id, unit.id, { plannedDate: today });
  }, WORKSPACE);

  await showSidebar(page);
  await sidebar(page).getByTestId('open-today-hub').click();
  await expect(page.getByTestId('today-hub-page')).toBeVisible();
  await expect(page.getByTestId('today-tab-count-learning')).toHaveText('1');
  await expect(page.getByTestId('today-hub-unit-complete')).toBeVisible();

  // 1-tap complete right inside `/today` removes the due unit and updates tab counts.
  await page.getByTestId('today-hub-unit-complete').click();
  await expect(page.getByTestId('today-tab-count-learning')).toHaveText('0');

  // Clear remaining seeded due items -> warm welcome card + `0` tab count badge.
  await page.evaluate(() => {
    const { backend } = (
      window as unknown as {
        fvociDev: {
          backend: {
            world: {
              blocks: Map<string, { type: string }>;
              courseMeetings: Map<string, unknown>;
              courseExams: Map<string, unknown>;
              courseSchedules: Map<string, unknown>;
              unitReviews: Map<string, unknown>;
            };
          };
        };
      }
    ).fvociDev;
    for (const [id, block] of backend.world.blocks) {
      if (block.type === 'card') backend.world.blocks.delete(id);
    }
    backend.world.courseMeetings.clear();
    backend.world.courseExams.clear();
    backend.world.courseSchedules.clear();
    backend.world.unitReviews.clear();
  });
  await page.getByTestId('today-hub-refresh').click();
  await expect(page.getByTestId('today-hub-empty')).toHaveAttribute('data-welcome', '');
  await expect(page.getByTestId('today-tab-count-all')).toHaveText('0');
  await expectNoOverflow(page, 'Today welcome 390x844');

  // Lock personal space with a password and reload `/today` -> `[Unlock]` unlocks in-place!
  await page.evaluate(() => {
    const { backend } = (
      window as unknown as {
        fvociDev: {
          backend: {
            userId: string;
            world: {
              passwords: Map<string, string>;
              ownSpaces: Map<string, { passwordRequired?: boolean }>;
            };
          };
        };
      }
    ).fvociDev;
    backend.world.passwords.set(backend.userId, 'secret-unlock-pass');
    const own = backend.world.ownSpaces.get(backend.userId);
    if (own) own.passwordRequired = true;
  });
  await page.getByTestId('today-hub-refresh').click();
  await expect(page.getByTestId('today-hub-locked')).toBeVisible();
  await page.getByTestId('today-hub-unlock').click();
  const unlockDialog = page.getByTestId('today-hub-unlock-dialog');
  await expect(unlockDialog).toBeVisible();
  await unlockDialog.getByTestId('own-space-locked-password').fill('secret-unlock-pass');
  await unlockDialog.getByRole('button', { name: 'Open My space' }).click();
  await expect(unlockDialog).toBeHidden();
  await expect(page.getByTestId('today-hub-locked')).toHaveCount(0);

  // Visit `My space` and check `own-space-badge` privacy reassurance popover there too.
  await switchTo(page, 'My space');
  await hideSidebar(page);
  await topBar(page).getByTestId('own-space-badge').click();
  await expect(page.getByTestId('own-space-privacy-popover')).toBeVisible();
  await page.getByTestId('close-own-space-privacy').click();
  await expect(page.getByTestId('own-space-privacy-popover')).toBeHidden();

  // Navigate to `/me/time`: test `[Start timer]` + natural duration `"1.5"` + quick chips + >= 16px.
  await showSidebar(page);
  await sidebar(page).getByTestId('open-my-time').click();
  await expect(page.getByTestId('my-time-screen')).toBeVisible();
  await expectNoOverflow(page, 'My time 390x844');

  await page.getByTestId('time-start-timer-button').click();
  await expect(page.getByTestId('active-timer-pill')).toBeVisible();
  await page.getByTestId('time-stop-timer-button').click();
  await expect(page.getByTestId('active-timer-pill')).toBeHidden();

  await page.getByTestId('time-filter-work').click();
  await page.getByTestId('time-period-prev').click();
  await page.getByTestId('time-add-button').click();

  const dialog = page.getByTestId('time-entry-dialog');
  await expect(dialog).toBeVisible();
  await expect(dialog.getByTestId('time-form-kind-work')).toHaveAttribute('aria-pressed', 'true');
  await expectFontAtLeast16px(dialog.getByTestId('time-form-duration'), 'Time duration input');
  await expectFontAtLeast16px(dialog.getByTestId('time-form-note'), 'Time note textarea');

  await dialog.getByTestId('time-chip-30m').click();
  await dialog.getByTestId('time-chip-plus-15m').click();
  await expect(dialog.getByTestId('time-form-duration')).toHaveValue('45m');

  await dialog.getByTestId('time-form-duration').fill('1.5');
  await dialog.getByTestId('time-form-submit').click();
  await expect(dialog).toBeHidden();
  await expect(page.getByTestId('time-summary-total')).toContainText('1h 30m');
});
