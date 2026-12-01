/**
 * Browser Back/Forward (`popstate`) context preservation end-to-end across
 * desktop, middle, and mobile stages (Chromium and WebKit):
 * 1. Workspace A -> `/today` -> Workspace B card -> `goBack()` restores Workspace A
 *    (sidebar workspace + TodayHub tabs).
 * 2. Board -> Card A -> Subcard B -> `goBack()` (Card A) -> `goForward()` (Card B)
 *    -> Close button (returns to Board; extra `goBack()` leaves the board without
 *    resurrecting Card B or Card A).
 * 3. Board view search -> navigate to another container -> `goBack()` restores
 *    the search query and filtered cards.
 * 4. Course `Units -> Meetings -> Exams` tabs + Diary past-year expansion ->
 *    navigate elsewhere -> `goBack()` restores exact tab/unit and past year.
 * 5. Nested overlays over stacked cards (Card A -> Subcard B -> BodyVersions) ->
 *    sequential `goBack()` peels one layer at a time while preserving card context.
 */
import { expect, test, type Page } from '@playwright/test';

import { ON_A_CARD, ON_A_VIEW, WORKSPACE } from './address.ts';
import { MORNING, openDiary, year } from './diary.support.ts';
import { boardLink, FIRST_BOARD, openApp, showSidebar, sidebar, topBar } from './shell.support.ts';
import { editor, openVersions, rows, versions } from './versions.support.ts';
import { goInside } from './wiki.support.ts';

test.use({ timezoneId: 'Asia/Seoul', locale: 'en-US' });
test.describe.configure({ mode: 'parallel', timeout: 90_000 });

async function closeCardDialog(page: Page): Promise<void> {
  const close = page.getByTestId('card-close');
  if (await close.isVisible()) await close.click();
  else await page.getByTestId('card-back').click();
  await expect(page.getByTestId('card-dialog')).toHaveCount(0);
}

test('1. /today restores Workspace A context (sidebar & tabs) on goBack() after opening a Workspace B card', async ({
  page,
}) => {
  await openApp(page);

  const info = await page.evaluate(async () => {
    const { backend } = (
      window as unknown as {
        fvociDev: {
          backend: {
            me(): Promise<{ id: string }>;
            workspaces(): Promise<{ id: string; title: string; kind: string }[]>;
            createBoard(
              workspaceId: string,
              draft: Record<string, unknown>,
              view: Record<string, unknown>,
            ): Promise<{ board: { id: string } }>;
            createCard(boardId: string, draft: Record<string, unknown>): Promise<{ id: string }>;
          };
        };
      }
    ).fvociDev;
    const me = await backend.me();
    const list = await backend.workspaces();
    const wsA = list.find((one) => one.kind !== 'personal');
    const wsB = list.find((one) => one.kind === 'personal');
    if (!wsA || !wsB) throw new Error('expected shared and personal workspaces');

    const today = new Date().toISOString().slice(0, 10);
    const { board } = await backend.createBoard(
      wsB.id,
      {
        title: 'Personal Errands',
        cardProperties: [
          { id: 'due', name: 'Due', type: 'date', options: [] },
          { id: 'assignee', name: 'Assignee', type: 'person', options: [] },
        ],
      },
      {
        title: 'Board',
        fields: {
          viewType: 'board',
          visibleGroups: [''],
          hiddenGroups: [],
          sort: [],
          filter: { operation: 'and', filters: [] },
        },
      },
    );
    await backend.createCard(board.id, {
      title: 'Cross-space task',
      properties: {
        due: { from: today },
        assignee: me.id,
      },
    });
    return { wsAId: wsA.id, wsATitle: wsA.title, wsBId: wsB.id };
  });

  // Open /today while in Workspace A.
  await showSidebar(page);
  await expect(sidebar(page).getByTestId('workspace-switcher')).toContainText(info.wsATitle);
  await sidebar(page).getByTestId('open-today-hub').click();
  await expect(page).toHaveURL(/\/today$/u);
  await expect(page.getByTestId('today-hub-page')).toBeVisible();
  await expect(page.getByTestId('today-hub-tabs')).toBeVisible();

  // Click the due card belonging to Workspace B.
  const crossCard = page
    .getByTestId('today-hub-cards')
    .getByRole('button', { name: /Cross-space task/u });
  await expect(crossCard).toBeVisible();
  await crossCard.click();

  await expect(page).toHaveURL(new RegExp(`/w/${info.wsBId}/boards/`, 'u'));
  await expect(page.getByTestId('card-dialog')).toBeVisible();
  await expect(page.getByTestId('card-title')).toHaveValue('Cross-space task');

  // Browser Back returns to /today and restores Workspace A in sidebar and TodayHub tabs.
  await page.goBack();
  await expect(page).toHaveURL(/\/today$/u);
  await expect(page.getByTestId('today-hub-page')).toBeVisible();
  await showSidebar(page);
  await expect(sidebar(page).getByTestId('workspace-switcher')).toContainText(info.wsATitle);

  // Clicking "Today's learning" uses restored Workspace A, not Workspace B.
  const closeSidebar = sidebar(page).getByTestId('close-sidebar');
  if (await closeSidebar.isVisible()) await closeSidebar.click();
  await page.getByTestId('today-tab-learning').click();
  await expect(page).toHaveURL(new RegExp(`/w/${info.wsAId}/learning/today$`, 'u'));
});

test('2. stacked card navigation (Board -> Card A -> Subcard B) preserves Back/Forward and exits cleanly on Close', async ({
  page,
}) => {
  await openApp(page);
  const firstBoardUrl = page.url();

  // Navigate to a second board so a final goBack() after Close proves neither Card A nor B resurrects.
  await showSidebar(page);
  await boardLink(page, 'Getting started with fvoci').click();
  await expect(topBar(page).getByTestId('board-title')).toHaveValue('Getting started with fvoci');
  await expect(page).toHaveURL(ON_A_VIEW);
  const secondBoardUrl = page.url();

  // Open Card A from the board.
  const cardA = page.locator('[data-card]', { hasText: 'Open a card' }).first();
  await expect(cardA).toBeVisible();
  await cardA.click();
  const dialog = page.getByTestId('card-dialog');
  await expect(dialog).toBeVisible();
  await expect(page).toHaveURL(ON_A_CARD);
  await expect(page.getByTestId('card-title')).toHaveValue('Open a card');
  const cardAUrl = page.url();

  // Create Subcard B under Card A and open it inside the dialog.
  await dialog.getByTestId('card-subcards-add').click();
  const subInput = dialog.getByTestId('subcard-new-input');
  await subInput.fill('Nested Subcard B');
  await subInput.press('Enter');
  const subBtn = dialog.locator('[data-subcard-open]', { hasText: 'Nested Subcard B' });
  await expect(subBtn).toBeVisible();
  await subBtn.click();

  await expect(page).toHaveURL(ON_A_CARD);
  expect(page.url()).not.toBe(cardAUrl);
  await expect(page.getByTestId('card-title')).toHaveValue('Nested Subcard B');
  const cardBUrl = page.url();

  // Back returns from Subcard B to Card A (not all the way to the board).
  await page.goBack();
  await expect(page).toHaveURL(cardAUrl);
  await expect(dialog).toBeVisible();
  await expect(page.getByTestId('card-title')).toHaveValue('Open a card');

  // Forward returns from Card A back to Subcard B.
  await page.goForward();
  await expect(page).toHaveURL(cardBUrl);
  await expect(dialog).toBeVisible();
  await expect(page.getByTestId('card-title')).toHaveValue('Nested Subcard B');

  // Closing the dialog exits both cards cleanly to Board 2.
  await closeCardDialog(page);
  await expect(page).toHaveURL(secondBoardUrl);

  // One more Back leaves Board 2 for Board 1 — neither Card A nor Subcard B resurrects.
  await page.goBack();
  await expect(page).toHaveURL(firstBoardUrl);
  await expect(dialog).toHaveCount(0);
  await expect(topBar(page).getByTestId('board-title')).toHaveValue(FIRST_BOARD);
});

test('3. board view search query and filtered cards restore on goBack() from another container', async ({
  page,
}) => {
  await openApp(page);
  await showSidebar(page);
  await boardLink(page, 'Getting started with fvoci').click();
  await expect(topBar(page).getByTestId('board-title')).toHaveValue('Getting started with fvoci');
  await expect(page).toHaveURL(ON_A_VIEW);
  const kanbanUrl = page.url();

  const cards = page.locator('[data-card]');
  await expect(cards.first()).toBeVisible();
  const totalCount = await cards.count();
  expect(totalCount).toBeGreaterThan(1);

  // Open board view search and filter down to a single matching card.
  await page.getByTestId('view-header').locator('[data-tool="search"]').click();
  const searchInput = page.getByTestId('view-search').locator('input');
  await expect(searchInput).toBeVisible();
  await searchInput.fill('Write in the body');
  await expect(cards).toHaveCount(1);
  await expect(cards.first()).toContainText('Write in the body');

  // Navigate to another container via the sidebar.
  await showSidebar(page);
  await boardLink(page, 'Issue tracker').click();
  await expect(topBar(page).getByTestId('board-title')).toHaveValue('Issue tracker');
  await expect(page).not.toHaveURL(kanbanUrl);

  // Browser Back returns to the Kanban board with the search query and filtered list intact.
  await page.goBack();
  await expect(page).toHaveURL(kanbanUrl);
  await expect(topBar(page).getByTestId('board-title')).toHaveValue('Getting started with fvoci');
  await expect(page.getByTestId('view-search').locator('input')).toHaveValue('Write in the body');
  await expect(cards).toHaveCount(1);
  await expect(cards.first()).toContainText('Write in the body');
});

test('4. course tabs (Units -> Meetings -> Exams) and diary past-year expansion restore on goBack()', async ({
  page,
}) => {
  // Part A: Diary past-year expansion restored via history.state on Back without mutating URL ?year=.
  await openDiary(page, MORNING);
  await page.getByTestId('diary-previous').click();
  await expect(page).toHaveURL(/\/11-20$/u);
  await expect(year(page, '2025-11-20')).toHaveCount(0);

  await page.getByTestId('diary-next').click();
  await expect(page).toHaveURL(/\/11-21$/u);
  await page.getByTestId('diary-earlier').click();
  const pastYear = year(page, '2025-11-21');
  await expect(pastYear.getByTestId('entry-blank')).toBeVisible();
  await pastYear.getByTestId('entry-blank').click();
  await expect(pastYear).toHaveAttribute('data-open', '');
  await expect(page).toHaveURL(/\/11-21$/u);

  // Move to next day and press Back -> 2025-11-21 stays open; one more Back -> 11-20 has no leaked 2025.
  await page.getByTestId('diary-next').click();
  await expect(page).toHaveURL(/\/11-22$/u);
  await page.goBack();
  await expect(page).toHaveURL(/\/11-21$/u);
  await expect(year(page, '2025-11-21')).toHaveAttribute('data-open', '');
  await page.goBack();
  await expect(page).toHaveURL(/\/11-20$/u);
  await expect(year(page, '2025-11-20')).toHaveCount(0);

  // Part B: Course Units -> Meetings -> Exams tabs + unit context across Back/Forward.
  const courseIds = await page.evaluate(async (wsId) => {
    const { backend } = (
      window as unknown as {
        fvociDev: {
          backend: {
            course: {
              createCourse(
                workspaceId: string,
                draft: Record<string, unknown>,
              ): Promise<{ id: string }>;
              createUnit(courseId: string, draft: Record<string, unknown>): Promise<{ id: string }>;
              meetings: {
                create(courseId: string, draft: Record<string, unknown>): Promise<{ id: string }>;
              };
              exams: {
                create(courseId: string, draft: Record<string, unknown>): Promise<{ id: string }>;
              };
            };
          };
        };
      }
    ).fvociDev;
    const course = await backend.course.createCourse(wsId, {
      title: 'Systems Design',
      visibility: 'open',
      minimumRole: 'viewer',
    });
    const unit1 = await backend.course.createUnit(course.id, { kind: 'unit', title: 'Caching' });
    const unit2 = await backend.course.createUnit(course.id, { kind: 'unit', title: 'Sharding' });
    await backend.course.meetings.create(course.id, {
      title: 'Kickoff sync',
      startsAt: Date.now() + 86_400_000,
    });
    await backend.course.exams.create(course.id, {
      title: 'Midterm',
      maxScore: 100,
    });
    return { courseId: course.id, unit1Id: unit1.id, unit2Id: unit2.id };
  }, WORKSPACE);

  await goInside(page, `/w/${WORKSPACE}/courses/${courseIds.courseId}/${courseIds.unit2Id}`);
  await expect(page.getByTestId('course-screen')).toBeVisible();
  await expect(page.getByTestId('course-tab-units')).toHaveAttribute('aria-selected', 'true');

  await page.getByTestId('course-tab-meetings').click();
  await expect(page).toHaveURL(new RegExp(`/${courseIds.unit2Id}\\?tab=meetings$`, 'u'));
  await expect(page.getByTestId('course-tab-meetings')).toHaveAttribute('aria-selected', 'true');

  await page.getByTestId('course-tab-exams').click();
  await expect(page).toHaveURL(new RegExp(`/${courseIds.unit2Id}\\?tab=exams$`, 'u'));
  await expect(page.getByTestId('course-tab-exams')).toHaveAttribute('aria-selected', 'true');

  // Back -> Meetings -> Back -> Units (preserving unit2) -> Forward -> Meetings.
  await page.goBack();
  await expect(page.getByTestId('course-tab-meetings')).toHaveAttribute('aria-selected', 'true');
  await page.goBack();
  await expect(page.getByTestId('course-tab-units')).toHaveAttribute('aria-selected', 'true');
  await expect(page).toHaveURL(new RegExp(`/${courseIds.unit2Id}$`, 'u'));
  await page.goForward();
  await expect(page.getByTestId('course-tab-meetings')).toHaveAttribute('aria-selected', 'true');
});

test('5. nested overlays over stacked cards peel one layer per goBack() while preserving card context', async ({
  page,
}) => {
  await openApp(page);
  await showSidebar(page);
  await boardLink(page, 'Getting started with fvoci').click();
  await expect(topBar(page).getByTestId('board-title')).toHaveValue('Getting started with fvoci');
  await expect(page).toHaveURL(ON_A_VIEW);
  const boardUrl = page.url();

  // Open Card A (`Open a card`) from the board.
  const cardA = page.locator('[data-card]', { hasText: 'Open a card' }).first();
  await expect(cardA).toBeVisible();
  await cardA.click();
  const dialog = page.getByTestId('card-dialog');
  await expect(dialog).toBeVisible();
  await expect(page.getByTestId('card-title')).toHaveValue('Open a card');
  const cardAUrl = page.url();

  // Create Subcard B and open it inside the dialog.
  await dialog.getByTestId('card-subcards-add').click();
  const subInput = dialog.getByTestId('subcard-new-input');
  await subInput.fill('Overlay Child Card');
  await subInput.press('Enter');
  const subBtn = dialog.locator('[data-subcard-open]', { hasText: 'Overlay Child Card' });
  await expect(subBtn).toBeVisible();
  await subBtn.click();
  await expect(page.getByTestId('card-title')).toHaveValue('Overlay Child Card');
  await expect(page.getByTestId('card-body')).toHaveAttribute('data-editor', 'ready');
  const cardBUrl = page.url();

  // Type into Subcard B's body so BodyVersions can keep and list a snapshot.
  await editor(page).click();
  await page.keyboard.type('Nested card body text');

  // Open BodyVersions overlay on top of Subcard B and keep a version snapshot.
  await openVersions(page);
  await expect(versions(page)).toBeVisible();
  await versions(page).getByTestId('body-versions-keep').click();
  await expect(rows(page).first()).toBeVisible();

  // On narrow viewports (<640px), reading a version pushes a 2nd overlay layer inside BodyVersions.
  if ((page.viewportSize()?.width ?? 0) < 640) {
    await rows(page).first().click();
    await expect(page.getByTestId('body-versions-back')).toBeVisible();
    await page.goBack();
    await expect(page.getByTestId('body-versions-back')).toHaveCount(0);
    await expect(versions(page)).toBeVisible();
    await expect(dialog).toBeVisible();
  }

  // Next Back: closes BodyVersions only; Subcard B stays open at its URL.
  await page.goBack();
  await expect(versions(page)).toHaveCount(0);
  await expect(dialog).toBeVisible();
  await expect(page).toHaveURL(cardBUrl);
  await expect(page.getByTestId('card-title')).toHaveValue('Overlay Child Card');

  // Next Back: returns from Subcard B to Card A.
  await page.goBack();
  await expect(dialog).toBeVisible();
  await expect(page).toHaveURL(cardAUrl);
  await expect(page.getByTestId('card-title')).toHaveValue('Open a card');

  // Final Back: closes Card A cleanly back to the board.
  await page.goBack();
  await expect(dialog).toHaveCount(0);
  await expect(page).toHaveURL(boardUrl);
});
