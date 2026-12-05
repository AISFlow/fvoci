/**
 * Mobile viewport (`390x844`, iPhone) layout sweep across all seven primary
 * screens: Today, Board, Wiki, Course, Diary, Org, and `/admin` (PIPA operator
 * console). Verifies zero horizontal overflow (`scrollWidth <= innerWidth`) and
 * that key interactive controls remain visible, within the viewport width, and
 * unobstructed. And the sidebar drawer at a phone's height with Safari's bars
 * (`390x660`) and without them, crowded: its list keeps its room, and what
 * waits to be joined, the trips and the tools of the workspace scroll in it.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { openDiary, switchTo } from './diary.support.ts';
import { openApp, showSidebar, sidebar, topBar } from './shell.support.ts';
import { goInside, newWiki, pageBody, wikiScreen } from './wiki.support.ts';

test.describe.configure({ timeout: 90_000 });
test.use({ viewport: { width: 390, height: 844 } });

test.beforeEach(({ page: _page }, testInfo) => {
  test.skip(
    testInfo.project.name !== 'mobile',
    '390x844 sweep runs on the mobile project (Chromium and WebKit)',
  );
});

interface OverflowSnapshot {
  innerWidth: number;
  docScrollWidth: number;
  bodyScrollWidth: number;
  offenders: string[];
}

/** Measures document horizontal overflow and names any element extending past `limitWidth`. */
async function measureOverflow(page: Page, limitWidth: number): Promise<OverflowSnapshot> {
  return page.evaluate((limit) => {
    const innerWidth = window.innerWidth;
    const offenders: string[] = [];
    for (const el of document.querySelectorAll('*')) {
      const style = getComputedStyle(el);
      if (style.display === 'none' || style.visibility === 'hidden') continue;
      const rect = el.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      // Ignore children safely clipped inside an overflow-scrolling/hidden ancestor.
      let clipped = false;
      let parent = el.parentElement;
      while (parent) {
        const overflowX = getComputedStyle(parent).overflowX;
        if (
          overflowX === 'hidden' ||
          overflowX === 'clip' ||
          overflowX === 'auto' ||
          overflowX === 'scroll'
        ) {
          clipped = true;
          break;
        }
        parent = parent.parentElement;
      }
      if (!clipped && rect.right > limit + 1) {
        const id = el.getAttribute('data-testid') ?? (el.id || el.tagName.toLowerCase());
        offenders.push(`${id}(right=${Math.round(rect.right)}>${limit})`);
        if (offenders.length >= 8) break;
      }
    }
    return {
      innerWidth,
      docScrollWidth: document.documentElement.scrollWidth,
      bodyScrollWidth: document.body.scrollWidth,
      offenders,
    };
  }, limitWidth);
}

/** Asserts zero horizontal overflow and that each key control is visible, in-bounds, and unobstructed. */
async function assertScreenFits(
  page: Page,
  screenName: string,
  controls: { name: string; locator: Locator }[],
): Promise<void> {
  const viewportWidth = page.viewportSize()?.width ?? 390;
  const snapshot = await measureOverflow(page, viewportWidth);
  expect(
    snapshot.innerWidth,
    `${screenName}: window.innerWidth (${snapshot.innerWidth}) > viewportWidth (${viewportWidth}); offenders=${snapshot.offenders.join(', ')}`,
  ).toBeLessThanOrEqual(viewportWidth);
  expect(
    snapshot.docScrollWidth,
    `${screenName}: documentElement.scrollWidth (${snapshot.docScrollWidth}) > viewportWidth (${viewportWidth}); offenders=${snapshot.offenders.join(', ')}`,
  ).toBeLessThanOrEqual(viewportWidth);
  expect(
    snapshot.bodyScrollWidth,
    `${screenName}: body.scrollWidth (${snapshot.bodyScrollWidth}) > viewportWidth (${viewportWidth})`,
  ).toBeLessThanOrEqual(viewportWidth);

  for (const { name, locator } of controls) {
    await expect(locator, `${screenName}: ${name} visible`).toBeVisible();
    await locator.scrollIntoViewIfNeeded();
    const box = await locator.boundingBox();
    expect(box, `${screenName}: ${name} has boundingBox`).not.toBeNull();
    if (!box) continue;
    expect(box.width, `${screenName}: ${name} width > 0`).toBeGreaterThan(0);
    expect(box.height, `${screenName}: ${name} height > 0`).toBeGreaterThan(0);
    expect(box.x, `${screenName}: ${name} not clipped on left`).toBeGreaterThanOrEqual(-0.5);
    expect(
      box.x + box.width,
      `${screenName}: ${name} right (${Math.round(box.x + box.width)}) fits within ${viewportWidth}px`,
    ).toBeLessThanOrEqual(viewportWidth + 0.5);

    const obstructed = await locator.evaluate((el, limit) => {
      const rect = el.getBoundingClientRect();
      const cx = Math.min(limit - 1, Math.max(0, rect.left + rect.width / 2));
      const cy = Math.min(window.innerHeight - 1, Math.max(0, rect.top + rect.height / 2));
      const hit = document.elementFromPoint(cx, cy);
      if (!hit) return 'elementFromPoint returned null';
      if (hit === el || el.contains(hit) || hit.contains(el)) return '';
      return `covered by ${hit.tagName.toLowerCase()}[data-testid="${hit.getAttribute('data-testid') ?? ''}"]`;
    }, viewportWidth);
    expect(obstructed, `${screenName}: ${name} not obstructed`).toBe('');
  }
}

/** Opens the mobile board view switcher sheet and navigates to the named view. */
async function switchBoardView(page: Page, viewName: string): Promise<void> {
  const viewsButton = page.getByTestId('view-header').locator('[data-tool="views"]');
  await expect(viewsButton).toBeVisible();
  await viewsButton.click();
  const sheet = page.getByRole('dialog', { name: 'Views' });
  await expect(sheet).toBeVisible();
  await sheet.getByRole('menuitem', { name: viewName, exact: true }).click();
  await expect(sheet).toHaveCount(0);
  await expect(viewsButton).toHaveText(viewName);
}

/** A course of a long Korean title with units of long titles due today, as the hub lists them. */
async function longTitledUnitsDueToday(page: Page): Promise<void> {
  await page.evaluate(async () => {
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
    const workspaceId = location.pathname.split('/')[2] ?? '';
    const { today } = await backend.accountToday();
    const course = await backend.course.createCourse(workspaceId, {
      // 31 characters: wider than a phone on one line.
      title: '아주 긴 강좌 제목이 여기에 들어갑니다 정말로 아주 길게',
      visibility: 'open',
    });
    for (const title of [
      '첫 번째 단원의 제목도 꽤 길게 이어집니다 끝까지',
      '둘째 단원',
      '셋째 단원',
    ]) {
      const unit = await backend.course.createUnit(course.id, { kind: 'unit', title });
      await backend.course.putUnitSchedule(course.id, unit.id, { plannedDate: today });
    }
  });
}

test('Today screen fits 390x844 with zero horizontal overflow', async ({ page }) => {
  await openApp(page);
  await longTitledUnitsDueToday(page);
  await showSidebar(page);
  await sidebar(page).getByTestId('open-today-hub').click();
  const hub = page.getByTestId('today-hub-page');
  await expect(hub).toBeVisible();
  const units = page.getByTestId('today-hub-units');
  await expect(units.getByRole('listitem')).toHaveCount(3);

  // The hub scrolls itself: nothing in it may be wider than it, a long title least of all.
  const widths = await hub.evaluate((el) => ({ scroll: el.scrollWidth, client: el.clientWidth }));
  expect(widths.scroll, `today-hub-page scrollWidth ${widths.scroll}`).toBeLessThanOrEqual(
    widths.client,
  );
  const lastPutOff = units.getByTestId('today-hub-put-off').first().getByRole('button').last();
  await assertScreenFits(page, 'Today', [
    { name: 'open-sidebar', locator: topBar(page).getByTestId('open-sidebar') },
    { name: 'open-search', locator: topBar(page).getByTestId('open-search') },
    { name: 'today-hub-tabs', locator: page.getByTestId('today-hub-tabs') },
    {
      name: 'today-hub-unit-complete',
      locator: units.getByTestId('today-hub-unit-complete').first(),
    },
    { name: 'today-hub-put-off +7', locator: lastPutOff },
  ]);
});

test('Board screen fits 390x844 across views with zero horizontal overflow', async ({ page }) => {
  await openApp(page);
  await expect(page.getByTestId('board-page')).toBeVisible();
  const viewsButton = page.getByTestId('view-header').locator('[data-tool="views"]');

  await assertScreenFits(page, 'Board (default view)', [
    { name: 'open-sidebar', locator: topBar(page).getByTestId('open-sidebar') },
    { name: 'open-search', locator: topBar(page).getByTestId('open-search') },
    { name: 'views-switcher', locator: viewsButton },
    { name: 'board-page', locator: page.getByTestId('board-page') },
  ]);

  // Switch explicitly to the seeded board's kanban view via the mobile view switcher.
  await switchBoardView(page, 'Status board');
  await expect(page.getByTestId('kanban')).toBeVisible();
  await assertScreenFits(page, 'Board (kanban view)', [
    { name: 'open-sidebar', locator: topBar(page).getByTestId('open-sidebar') },
    { name: 'open-search', locator: topBar(page).getByTestId('open-search') },
    { name: 'views-switcher', locator: viewsButton },
    { name: 'new-card', locator: page.getByTestId('new-card') },
    { name: 'kanban', locator: page.getByTestId('kanban') },
  ]);

  // Switch explicitly to the seeded board's table view via the mobile view switcher.
  await switchBoardView(page, 'Task table');
  await expect(page.getByTestId('table')).toBeVisible();
  await assertScreenFits(page, 'Board (table view)', [
    { name: 'open-sidebar', locator: topBar(page).getByTestId('open-sidebar') },
    { name: 'open-search', locator: topBar(page).getByTestId('open-search') },
    { name: 'views-switcher', locator: viewsButton },
    { name: 'new-card', locator: page.getByTestId('new-card') },
    { name: 'table', locator: page.getByTestId('table') },
  ]);
});

test('Wiki screen fits 390x844 with zero horizontal overflow', async ({ page }) => {
  await openApp(page);
  await newWiki(page, 'Mobile layout wiki');
  await expect(wikiScreen(page)).toBeVisible();

  // Empty wiki state fits 390px before the first page is created.
  await assertScreenFits(page, 'Wiki (empty)', [
    { name: 'open-sidebar', locator: topBar(page).getByTestId('open-sidebar') },
    { name: 'open-search', locator: topBar(page).getByTestId('open-search') },
    { name: 'open-page-tree', locator: page.getByTestId('open-page-tree') },
    { name: 'wiki-first-page', locator: page.getByTestId('wiki-first-page') },
  ]);

  // Create the first page and verify the page editor fits 390px as well.
  await page.getByTestId('wiki-first-page').click();
  await expect(pageBody(page)).toBeVisible();
  await assertScreenFits(page, 'Wiki (page editor)', [
    { name: 'open-sidebar', locator: topBar(page).getByTestId('open-sidebar') },
    { name: 'open-search', locator: topBar(page).getByTestId('open-search') },
    { name: 'open-page-tree', locator: page.getByTestId('open-page-tree') },
    { name: 'page-title', locator: page.getByTestId('page-title') },
    { name: 'page-body', locator: pageBody(page) },
  ]);
});

test('Course screen fits 390x844 with zero horizontal overflow', async ({ page }) => {
  await openApp(page);
  await showSidebar(page);
  // The drawer names the space the reader is in, which the phone's top bar leaves out.
  await expect(sidebar(page).getByTestId('sidebar-space')).not.toBeEmpty();
  await assertScreenFits(page, 'Sidebar drawer', [
    { name: 'sidebar-space', locator: sidebar(page).getByTestId('sidebar-space') },
  ]);
  await sidebar(page).getByTestId('add-board').click();
  const picker = page.getByTestId('template-picker');
  await expect(picker).toBeVisible();
  await picker.getByTestId('new-title').fill('Mobile layout course');
  await picker.getByTestId('new-course').click();
  await expect(page.getByTestId('course-screen')).toBeVisible();

  await assertScreenFits(page, 'Course', [
    { name: 'open-sidebar', locator: topBar(page).getByTestId('open-sidebar') },
    { name: 'open-search', locator: topBar(page).getByTestId('open-search') },
    { name: 'open-unit-tree', locator: page.getByTestId('open-unit-tree') },
  ]);
});

test('Diary screen fits 390x844 with zero horizontal overflow', async ({ page }) => {
  await openDiary(page);

  await assertScreenFits(page, 'Diary', [
    { name: 'open-sidebar', locator: topBar(page).getByTestId('open-sidebar') },
    { name: 'open-search', locator: topBar(page).getByTestId('open-search') },
    { name: 'diary-page', locator: page.getByTestId('diary-page') },
  ]);
});

test('Org administration screen fits 390x844 with zero horizontal overflow', async ({ page }) => {
  await openApp(page, '/?org=1');
  await showSidebar(page);
  const orgLink = sidebar(page).getByTestId('open-organization');
  await expect(orgLink).toBeVisible();
  const href = await orgLink.getAttribute('href');
  expect(href).toMatch(/^\/org\//);
  // Navigate via SPA router so the in-memory `?org=1` stub stays mounted.
  await goInside(page, href ?? '');
  await expect(page.getByTestId('org-page')).toBeVisible();
  await expect(page.getByTestId('org-workspaces')).toBeVisible();

  await assertScreenFits(page, 'Org (overview)', [
    { name: 'org-back', locator: page.getByTestId('org-back') },
    { name: 'new-workspace-name', locator: page.getByTestId('new-workspace-name') },
    { name: 'sso-set-up', locator: page.getByTestId('sso-set-up') },
    { name: 'org-name', locator: page.getByTestId('org-name') },
    { name: 'org-name-save', locator: page.getByTestId('org-name-save') },
    { name: 'org-api-tokens', locator: page.getByTestId('org-api-tokens') },
  ]);

  // Expand the SSO configuration form and verify every field fits within 390px.
  await page.getByTestId('sso-set-up').click();
  await expect(page.getByTestId('sso-issuer')).toBeVisible();
  await assertScreenFits(page, 'Org (SSO form expanded)', [
    { name: 'sso-issuer', locator: page.getByTestId('sso-issuer') },
    { name: 'sso-client', locator: page.getByTestId('sso-client') },
    { name: 'sso-save', locator: page.getByTestId('sso-save') },
  ]);
});

test('PIPA operator console (/admin) fits 390x844 across all 5 tabs with zero horizontal overflow', async ({
  page,
}) => {
  await openApp(page);
  await showSidebar(page);
  await sidebar(page).getByTestId('open-operator-admin').click();
  await expect(page.getByTestId('operator-admin-page')).toBeVisible();

  // Locked step-up gate fits 390px.
  await assertScreenFits(page, '/admin (step-up gate)', [
    { name: 'step-up-password', locator: page.getByTestId('operator-step-up-password') },
    { name: 'step-up-submit', locator: page.getByTestId('operator-step-up-submit') },
  ]);

  await page.getByTestId('operator-step-up-password').fill('operator-pass-1234');
  await page.getByTestId('operator-step-up-submit').click();
  await expect(page.getByTestId('operator-overview-tab')).toBeVisible();

  // Tab 1: Overview
  await assertScreenFits(page, '/admin (Overview)', [
    { name: 'tab-overview', locator: page.getByTestId('operator-tab-overview') },
    { name: 'metric-active-users', locator: page.getByTestId('metric-active-users') },
    { name: 'inspect-submit', locator: page.getByTestId('operator-inspect-submit') },
    { name: 'policies-submit', locator: page.getByTestId('operator-policies-submit') },
  ]);

  // Tab 2: Subjects (including rendered subject card and action controls)
  await page.getByTestId('operator-tab-subjects').click();
  await expect(page.getByTestId('operator-subjects-tab')).toBeVisible();
  await page.getByTestId('operator-search-query').fill('minjun');
  await page.getByTestId('operator-search-reason').fill('Mobile layout sweep check');
  await page.getByTestId('operator-search-submit').click();
  await expect(page.getByTestId('operator-subject-card')).toBeVisible();

  await assertScreenFits(page, '/admin (Subjects)', [
    { name: 'search-submit', locator: page.getByTestId('operator-search-submit') },
    { name: 'subject-card', locator: page.getByTestId('operator-subject-card') },
    { name: 'action-export', locator: page.getByTestId('operator-action-export') },
  ]);

  // Tab 3: Registers (Audit & Privilege logs)
  await page.getByTestId('operator-tab-registers').click();
  await expect(page.getByTestId('operator-registers-tab')).toBeVisible();
  await assertScreenFits(page, '/admin (Registers)', [
    { name: 'tab-registers', locator: page.getByTestId('operator-tab-registers') },
    { name: 'registers-tab', locator: page.getByTestId('operator-registers-tab') },
  ]);

  // Tab 4: Destructions
  await page.getByTestId('operator-tab-destructions').click();
  await expect(page.getByTestId('operator-destructions-tab')).toBeVisible();
  await assertScreenFits(page, '/admin (Destructions)', [
    { name: 'tab-destructions', locator: page.getByTestId('operator-tab-destructions') },
    { name: 'destructions-tab', locator: page.getByTestId('operator-destructions-tab') },
  ]);

  // Tab 5: Mail suppression, with a suppressed address's row (its digest is the widest text).
  await page.getByTestId('operator-tab-mail').click();
  await expect(page.getByTestId('operator-mail-tab')).toBeVisible();
  await page.getByTestId('operator-mail-address').fill('bounced@example.test');
  await page.getByTestId('operator-mail-reason').fill('Mobile layout sweep check');
  await page.getByTestId('operator-mail-suppress').click();
  await expect(page.getByTestId('operator-mail-row')).toHaveCount(1);
  await assertScreenFits(page, '/admin (Mail suppression)', [
    { name: 'tab-mail', locator: page.getByTestId('operator-tab-mail') },
    { name: 'mail-suppress', locator: page.getByTestId('operator-mail-suppress') },
    { name: 'mail-lookup-result', locator: page.getByTestId('operator-mail-lookup-result') },
    { name: 'mail-lift', locator: page.getByTestId('operator-mail-lift') },
  ]);
});

interface CrowdDev {
  backend: TripMaker;
  someoneElse(): {
    wiki: { createWiki(workspaceId: string, draft: object): Promise<{ id: string }> };
    course: { createCourse(workspaceId: string, draft: object): Promise<{ id: string }> };
  } & TripMaker;
}
interface TripMaker {
  trips(): Promise<{ createTrip(workspaceId: string, draft: object): Promise<{ id: string }> }>;
}

/** How many wait to be joined, as the fold at the foot of the list says; none without it. */
async function waitingCount(page: Page): Promise<number> {
  const fold = sidebar(page).getByTestId('open-to-join');
  if ((await fold.count()) === 0) return 0;
  const said = (await fold.getByRole('button').first().textContent()) ?? '';
  return Number(/\((\d+)\)/u.exec(said)?.[1] ?? Number.NaN);
}

/**
 * The reader's own private trip, and ten open containers of somebody else's (four wikis,
 * three courses, three trips) that the reader has not joined; then the workspace is left
 * and entered again, as a reload reads it, for what is not told live (`modulesOf`).
 */
async function crowdedWorkspace(page: Page): Promise<number> {
  await openApp(page, '/?org=1');
  await showSidebar(page);
  const before = await waitingCount(page);
  await page.evaluate(async () => {
    const dev = (window as unknown as { fvociDev: CrowdDev }).fvociDev;
    const workspaceId = location.pathname.split('/')[2] ?? '';
    const other = dev.someoneElse();
    const open = { visibility: 'open' };
    const mine = await dev.backend.trips();
    await mine.createTrip(workspaceId, { title: 'Spring Coast Trip', visibility: 'private' });
    const theirs = await other.trips();
    for (const n of [1, 2, 3, 4])
      await other.wiki.createWiki(workspaceId, { title: `Open wiki ${n}`, ...open });
    for (const n of [1, 2, 3]) {
      await other.course.createCourse(workspaceId, { title: `Open course ${n}`, ...open });
      await theirs.createTrip(workspaceId, { title: `Open trip ${n}`, ...open });
    }
  });
  await switchTo(page, 'My space');
  await switchTo(page, 'fvoci');
  await showSidebar(page);
  return before;
}

/** The drawer's list, its room and what scrolls in it, at a phone's width and `height`. */
async function sweepCrowdedDrawer(page: Page, height: number): Promise<void> {
  const before = await crowdedWorkspace(page);
  const list = sidebar(page).getByTestId('sidebar-list');
  await expect(list.getByRole('link', { name: 'Spring Coast Trip, trip' })).toBeVisible();
  await expect.poll(() => waitingCount(page)).toBe(before + 10);

  const fold = sidebar(page).getByTestId('open-to-join');
  const toggle = fold.getByRole('button').first();
  if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
  const waiting = fold.getByRole('link');
  await expect(waiting).toHaveCount(before + 10);
  await expect(fold.getByRole('link', { name: 'Open trip 2, trip' })).toBeAttached();

  const room = await list.evaluate((el) => el.clientHeight);
  expect(room, `the list keeps its room at 390x${height}`).toBeGreaterThanOrEqual(300);
  expect(await list.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(0);

  // Today and the graph side by side, each a target a finger finds.
  for (const testId of ['open-today-hub', 'open-graph']) {
    const box = await sidebar(page).getByTestId(testId).boundingBox();
    expect(box?.width ?? 0, `${testId} width`).toBeGreaterThanOrEqual(130);
    expect(box?.height ?? 0, `${testId} height`).toBeGreaterThanOrEqual(44);
  }

  const controls = [
    ...(await waiting.all()).map((locator, n) => ({ name: `open-to-join #${n + 1}`, locator })),
    ...['new-category', 'open-organization', 'open-operator-admin'].map((testId) => ({
      name: testId,
      locator: list.getByTestId(testId),
    })),
    ...['sidebar-open-search', 'add-board', 'workspace-switcher', 'open-settings'].map(
      (testId) => ({ name: testId, locator: sidebar(page).getByTestId(testId) }),
    ),
  ];
  await assertScreenFits(page, `Drawer 390x${height}`, controls);
  const listBox = await list.boundingBox();
  for (const { name, locator } of controls) {
    await locator.scrollIntoViewIfNeeded();
    const box = await locator.boundingBox();
    expect(box?.height ?? 0, `${name} height`).toBeGreaterThanOrEqual(44);
    if (
      ['sidebar-open-search', 'add-board', 'workspace-switcher', 'open-settings'].includes(name)
    ) {
      expect(await list.locator(`[data-testid="${name}"]`).count(), `${name} pinned`).toBe(0);
    } else if (box && listBox) {
      // Reached by scrolling the list, inside it.
      expect(box.y, `${name} top in the list`).toBeGreaterThanOrEqual(listBox.y - 0.5);
      expect(box.y + box.height, `${name} bottom in the list`).toBeLessThanOrEqual(
        listBox.y + listBox.height + 0.5,
      );
    }
  }
}

for (const height of [660, 844]) {
  test.describe(`a crowded drawer at 390x${height}`, () => {
    test.use({ viewport: { width: 390, height } });

    test(`keeps the list's room, lists the trips, and scrolls all that waits and the tools`, async ({
      page,
    }) => {
      await sweepCrowdedDrawer(page, height);
    });
  });
}
