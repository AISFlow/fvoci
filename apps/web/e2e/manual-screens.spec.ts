/**
 * Automated Korean visual manual & layout audit screenshot suite (`FVOCI_SCREENS=1`).
 *
 * Captures 34 crisp screenshots (`1280×800` desktop `<name>-wide.png` and
 * `390×844` phone `<name>-390.png`) into `target/screens/manual/` across all 17
 * core screens using realistic Korean workspace & personal-space data, while
 * asserting zero horizontal overflow on every viewport.
 */
import { mkdirSync } from 'node:fs';
import path from 'node:path';

import { expect, test, type Page } from '@playwright/test';

import { addressOf } from './address.ts';
import { primaryKey } from './keyboard.support.ts';
import { seedKoreanManualWorld, type SeededManualPlaces } from './manual-screens.support.ts';
import { screensDir } from './screens.ts';
import { hideSidebar, openApp, pressInBar, showSidebar, sidebar } from './shell.support.ts';
import { goInside } from './wiki.support.ts';

test.skip(process.env.FVOCI_SCREENS !== '1', 'run with FVOCI_SCREENS=1 to generate manual screens');
test.use({
  locale: 'ko-KR',
  timezoneId: 'Asia/Seoul',
  reducedMotion: 'reduce',
});

const OUT_DIR = screensDir('manual');
const WIDE = { width: 1280, height: 800 } as const;
const NARROW = { width: 390, height: 844 } as const;
const FIXED_NOW = new Date('2026-11-18T10:30:00+09:00');

async function snap(page: Page, name: string, size: 'wide' | '390'): Promise<void> {
  const width = size === 'wide' ? WIDE.width : NARROW.width;
  const scrollWidth = await page.evaluate(() => document.documentElement.scrollWidth);
  expect(scrollWidth, `${name}-${size} horizontal overflow`).toBeLessThanOrEqual(width);
  await page.screenshot({
    path: path.join(OUT_DIR, `${name}-${size}.png`),
    animations: 'disabled',
  });
}

async function capturePair(
  page: Page,
  name: string,
  prepare: (size: 'wide' | '390') => Promise<void>,
  cleanupAfterEach?: (size: 'wide' | '390') => Promise<void>,
): Promise<void> {
  for (const [size, box] of [
    ['wide', WIDE],
    ['390', NARROW],
  ] as const) {
    await page.setViewportSize(box);
    await hideSidebar(page);
    await prepare(size);
    await snap(page, name, size);
    if (cleanupAfterEach) await cleanupAfterEach(size);
  }
}

async function switchWorkspaceIfNeeded(
  page: Page,
  places: SeededManualPlaces,
  targetWorkspaceId: string,
): Promise<void> {
  if (page.url().includes(`/w/${targetWorkspaceId}/`)) return;
  const targetPath =
    targetWorkspaceId === places.personalWorkspaceId
      ? `/w/${places.personalWorkspaceId}/courses/${places.personalCourseId}/${places.personalUnitId}`
      : addressOf({
          workspaceId: places.sharedWorkspaceId,
          boardId: places.boardId,
          viewId: places.views.kanban,
        });
  await goInside(page, targetPath);
}

test('captures all 17 Korean desktop (1280×800) and mobile (390×844) manual screens cleanly', async ({
  page,
}, info) => {
  test.skip(info.project.name !== 'desktop', 'run once on the desktop Chromium project');
  test.setTimeout(180_000);
  mkdirSync(OUT_DIR, { recursive: true });

  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
  await page.clock.setFixedTime(FIXED_NOW);
  await page.setViewportSize(WIDE);
  await openApp(page);

  const places = await seedKoreanManualWorld(page);
  // Hop through personal -> shared workspace so Workspace reloads the Korean workspace name & lists.
  await goInside(
    page,
    `/w/${places.personalWorkspaceId}/courses/${places.personalCourseId}/${places.personalUnitId}`,
  );
  await expect(page.getByTestId('course-screen')).toBeVisible();
  await goInside(
    page,
    addressOf({
      workspaceId: places.sharedWorkspaceId,
      boardId: places.boardId,
      viewId: places.views.kanban,
    }),
  );
  await expect(page.getByTestId('board-page')).toBeVisible();

  // 01. Today Hub (`전체` 탭)
  await capturePair(page, '01-today-hub', async () => {
    await switchWorkspaceIfNeeded(page, places, places.sharedWorkspaceId);
    await goInside(page, '/today');
    await expect(page.getByTestId('today-hub-page')).toBeVisible();
    await page.getByTestId('today-tab-all').click();
    await expect(page.getByTestId('today-hub-diaries')).toBeVisible();
  });

  // 01b. Today Hub (`오늘의 학습` 탭) — in personal space where overdue + due-today study units live.
  await capturePair(page, '01b-today-learning', async () => {
    await switchWorkspaceIfNeeded(page, places, places.personalWorkspaceId);
    await goInside(page, '/today');
    await expect(page.getByTestId('today-hub-page')).toBeVisible();
    await page.getByTestId('today-tab-learning').click();
    await expect(page.getByTestId('learning-today-view')).toBeVisible();
    await expect(page.getByTestId('learning-overdue-section')).toBeVisible();
  });

  // 02. My Time (`내 시간` 주간 요약 + 기록 목록)
  await switchWorkspaceIfNeeded(page, places, places.sharedWorkspaceId);
  await capturePair(page, '02-my-time', async () => {
    await goInside(page, '/me/time');
    await expect(page.getByTestId('my-time-screen')).toBeVisible();
    await page.getByTestId('time-period-week').click();
    await expect(page.getByTestId('time-entry-row').first()).toBeVisible();
  });

  // 03. Board — Kanban View + Quick Filters
  await capturePair(page, '03-board-kanban', async () => {
    await goInside(
      page,
      addressOf({
        workspaceId: places.sharedWorkspaceId,
        boardId: places.boardId,
        viewId: places.views.kanban,
      }),
    );
    await expect(page.getByTestId('kanban')).toBeVisible();
    await expect(page.locator('[data-card]').first()).toBeVisible();
  });

  // 04. Board — Table View
  await capturePair(page, '04-board-table', async () => {
    await goInside(
      page,
      addressOf({
        workspaceId: places.sharedWorkspaceId,
        boardId: places.boardId,
        viewId: places.views.table,
      }),
    );
    await expect(page.getByTestId('table')).toBeVisible();
    await expect(
      page.getByTestId('table').locator('[role="row"][data-card]').first(),
    ).toBeVisible();
  });

  // 05. Board — Gallery View
  await capturePair(page, '05-board-gallery', async () => {
    await goInside(
      page,
      addressOf({
        workspaceId: places.sharedWorkspaceId,
        boardId: places.boardId,
        viewId: places.views.gallery,
      }),
    );
    await expect(page.getByTestId('gallery')).toBeVisible();
    await expect(page.locator('[data-card]').first()).toBeVisible();
  });

  // 06. Board — Calendar View
  await capturePair(page, '06-board-calendar', async () => {
    await goInside(
      page,
      addressOf({
        workspaceId: places.sharedWorkspaceId,
        boardId: places.boardId,
        viewId: places.views.calendar,
      }),
    );
    await expect(page.getByTestId('calendar')).toBeVisible();
  });

  // 07. Board — Gantt View
  await capturePair(page, '07-board-gantt', async () => {
    await goInside(
      page,
      addressOf({
        workspaceId: places.sharedWorkspaceId,
        boardId: places.boardId,
        viewId: places.views.gantt,
      }),
    );
    await expect(page.getByTestId('gantt')).toBeVisible();
    await expect(page.getByTestId('gantt').locator('[data-bar]').first()).toBeVisible();
  });

  // 08. Card Detail (Rich card with properties, body, sub-cards, reactions & comments)
  await capturePair(
    page,
    '08-card-detail',
    async () => {
      await goInside(
        page,
        addressOf({
          workspaceId: places.sharedWorkspaceId,
          boardId: places.boardId,
          viewId: places.views.kanban,
          cardId: places.richCardId,
        }),
      );
      const dialog = page.getByTestId('card-dialog');
      await expect(dialog).toBeVisible();
      await expect(dialog.getByTestId('card-body')).toHaveAttribute('data-editor', 'ready');
      await expect(dialog.getByTestId('subcards-list')).toBeVisible();
      await expect(dialog.getByTestId('card-comments').locator('[data-comment]')).toHaveCount(1);
    },
    async () => {
      await goInside(
        page,
        addressOf({
          workspaceId: places.sharedWorkspaceId,
          boardId: places.boardId,
          viewId: places.views.kanban,
        }),
      );
      await expect(page.getByTestId('card-dialog')).toHaveCount(0);
    },
  );

  // 08b. Blank New Card (verifying folded single-line inline action bar & decluttered empty sections)
  await capturePair(
    page,
    '08b-card-blank',
    async () => {
      await goInside(
        page,
        addressOf({
          workspaceId: places.sharedWorkspaceId,
          boardId: places.secondaryBoardId,
          viewId: places.secondaryViewId,
          cardId: places.blankCardId,
        }),
      );
      const dialog = page.getByTestId('card-dialog');
      await expect(dialog).toBeVisible();
      await expect(dialog.getByTestId('card-body')).toHaveAttribute('data-editor', 'ready');
      await expect(dialog.getByTestId('card-inline-actions')).toBeVisible();
      await expect(dialog.getByTestId('card-subcards-add')).toBeVisible();
      await expect(dialog.getByTestId('card-subcards')).toHaveCount(0);
    },
    async () => {
      await goInside(
        page,
        addressOf({
          workspaceId: places.sharedWorkspaceId,
          boardId: places.secondaryBoardId,
          viewId: places.secondaryViewId,
        }),
      );
      await expect(page.getByTestId('card-dialog')).toHaveCount(0);
    },
  );

  // 09. Wiki Page (`w-72` tree + Korean multi-heading document + right TOC on wide)
  await capturePair(
    page,
    '09-wiki-page',
    async (size) => {
      await goInside(
        page,
        `/w/${places.sharedWorkspaceId}/wikis/${places.wikiId}/${places.wikiPageId}`,
      );
      await expect(page.getByTestId('page-body')).toHaveAttribute('data-editor', 'ready');
      if (size === 'wide') {
        const closeSidebar = page.getByTestId('close-sidebar');
        if (await closeSidebar.isVisible()) await closeSidebar.click();
        await expect(page.getByTestId('page-outline-beside')).toBeVisible();
      } else {
        await expect(page.getByTestId('open-page-tree')).toBeVisible();
      }
    },
    async (size) => {
      if (size === 'wide') {
        const expand = page.getByTestId('expand-sidebar');
        if (await expand.isVisible()) await expand.click();
      }
    },
  );

  // 10. Personal Course Unit (`영어 원서 & 알고리즘 개인 학습`: `w-72` tree + 1-row unit meta + compact footer)
  await capturePair(page, '10-course-unit', async (size) => {
    await goInside(
      page,
      `/w/${places.personalWorkspaceId}/courses/${places.personalCourseId}/${places.personalUnitId}`,
    );
    await expect(page.getByTestId('unit-body')).toHaveAttribute('data-editor', 'ready');
    await expect(page.getByTestId('unit-meta-row')).toBeVisible();
    await expect(page.getByTestId('unit-footer-actions')).toBeVisible();
    if (size === 'wide') {
      await expect(page.getByTestId('unit-tree')).toBeVisible();
      await expect(page.getByTestId('course-schedule-panel')).toBeVisible();
    }
  });

  // 11. Course Schedule Dialog (`학습 일정` + `course-schedule-no-auto-shift`)
  await capturePair(
    page,
    '11-course-schedule',
    async (size) => {
      await goInside(
        page,
        `/w/${places.personalWorkspaceId}/courses/${places.personalCourseId}/${places.personalUnitId}`,
      );
      await expect(page.getByTestId('unit-body')).toHaveAttribute('data-editor', 'ready');
      if (size === '390') {
        await page.getByTestId('open-unit-tree').click();
        await expect(page.getByTestId('unit-tree')).toBeVisible();
      }
      await page.getByTestId('open-course-schedule').click();
      const dialog = page.getByTestId('course-schedule-dialog');
      await expect(dialog).toBeVisible();
      await expect(dialog.getByTestId('course-schedule-no-auto-shift')).toBeVisible();
    },
    async () => {
      const dialog = page.getByTestId('course-schedule-dialog');
      if (await dialog.isVisible()) {
        await dialog.getByTestId('close-course-schedule').click();
        await expect(dialog).toBeHidden();
      }
      const opener = page.getByTestId('open-unit-tree');
      if ((await opener.isVisible()) && (await opener.getAttribute('aria-expanded')) === 'true') {
        await page.getByTestId('unit-tree-panel').press('Escape');
      }
    },
  );

  // 12. 3-Year Diary (`12-diary-3year`: 1-line `DayHeader` + streak badge + 2026 & 2025 side-by-side)
  await capturePair(page, '12-diary-3year', async () => {
    await goInside(
      page,
      `/w/${places.personalWorkspaceId}/diaries/${places.diaryId}/${places.diaryMonthDay}`,
    );
    await expect(page.getByTestId('diary-page')).toBeVisible();
    await expect(page.getByTestId('diary-streak-badge')).toBeVisible();
    await expect(page.getByTestId('diary-year')).toHaveCount(2);
    await expect(
      page.locator('[data-testid="diary-year"][data-date="2026-11-18"]').getByTestId('entry-body'),
    ).toHaveAttribute('data-editor', 'ready');
  });

  // Switch back to shared workspace for Search, Share, and Account Settings.
  await switchWorkspaceIfNeeded(page, places, places.sharedWorkspaceId);

  // 13. Unified Search Dialog (`⌘K` 통합 검색)
  await capturePair(
    page,
    '13-search-dialog',
    async () => {
      await goInside(
        page,
        addressOf({
          workspaceId: places.sharedWorkspaceId,
          boardId: places.boardId,
          viewId: places.views.kanban,
        }),
      );
      await expect(page.getByTestId('kanban')).toBeVisible();
      await page.keyboard.press(await primaryKey(page, 'k'));
      const dialog = page.getByTestId('search-dialog');
      await expect(dialog).toBeVisible();
      await dialog.getByTestId('search-field').fill('아키텍처');
      await expect(dialog.getByRole('option').first()).toBeVisible();
    },
    async () => {
      await page.keyboard.press('Escape');
      await expect(page.getByTestId('search-dialog')).toBeHidden();
    },
  );

  // 14. Share & Members Dialog (`공유 및 구성원` 대화상자 on shared course with member progress)
  await capturePair(
    page,
    '14-share-dialog',
    async () => {
      await goInside(page, `/w/${places.sharedWorkspaceId}/courses/${places.sharedCourseId}`);
      await expect(page.getByTestId('course-screen')).toBeVisible();
      await pressInBar(page, 'share-course');
      const dialog = page.getByTestId('share-dialog');
      await expect(dialog).toBeVisible();
      await expect(dialog.getByTestId('share-link')).toBeVisible();
      await expect(dialog.getByTestId('member-course-progress').first()).toBeVisible();
    },
    async () => {
      await page.keyboard.press('Escape');
      await expect(page.getByTestId('share-dialog')).toBeHidden();
    },
  );

  // 15. Account Settings Dialog (`계정 설정`)
  await capturePair(
    page,
    '15-account-settings',
    async () => {
      await goInside(
        page,
        addressOf({
          workspaceId: places.sharedWorkspaceId,
          boardId: places.boardId,
          viewId: places.views.kanban,
        }),
      );
      await showSidebar(page);
      await sidebar(page).getByTestId('open-settings').click();
      await expect(page.getByTestId('settings-dialog')).toBeVisible();
    },
    async () => {
      await page.keyboard.press('Escape');
      await expect(page.getByTestId('settings-dialog')).toBeHidden();
    },
  );
});
