/**
 * The forms outside the trip on a phone held upright, 390 and 360 pixels
 * wide and 660 high, in the comfortable density a finger gets:
 * - no dialog, form or page is wider than its box (`scrollWidth`), and no
 *   field reaches past the dialog it is in;
 * - every field is of 16px text, so iOS Safari does not zoom into it, and
 *   stays so once the phone is turned and the window is `md` wide;
 * - a date beside a time (or a start beside an end, a presenter beside a
 *   host) never overlaps the other, and a field a finger has to hit is
 *   44px high.
 * - a select keeps 32px at its end for its arrow, in the bottom sheet a
 *   picker becomes on a phone too.
 * The course's meeting and schedule dialogs and a unit's schedule, "My
 * time"'s entry form, the board's sharing dialog, a card's due date with its
 * time and repeat, the graph's search, and the table and kanban views of a
 * board. The workspace's people (PeoplePanel) are not here: the backend in
 * memory has no people to manage (lib/state/people.ts).
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { boardPath, WORKSPACE } from './address.ts';
import {
  chooseFromMenu,
  openApp,
  pressInBar,
  showSidebar,
  sidebar,
  topBar,
} from './shell.support.ts';
import { goInside } from './wiki.support.ts';

test.describe.configure({ timeout: 90_000 });
test.use({ locale: 'ko-KR', timezoneId: 'Asia/Seoul' });

test.beforeEach(({ page: _page }, testInfo) => {
  test.skip(
    testInfo.project.name !== 'mobile',
    'phone widths run on the mobile project (Chromium and WebKit)',
  );
});

/** The height of a field a finger has to hit (`--spacing-touch`, 44px), less rounding. */
const TOUCH = 43.5;
/** A phone of 390 turned on its side: as wide as `md`, its pointer still a finger. */
const LANDSCAPE = { width: 844, height: 390 };

/** Fields that take text from a keyboard or a picker: not boxes to tick. */
const FIELDS =
  'input:not([type="checkbox"]):not([type="radio"]):not([type="hidden"]):not([type="file"]):not([type="range"]):not([type="color"]), select, textarea';

async function comfortable(page: Page): Promise<void> {
  await page.addInitScript(() => {
    localStorage.setItem(
      'fvoci:display',
      JSON.stringify({ theme: 'system', density: 'comfortable' }),
    );
  });
}

/** A dialog opens with a zoom from 95%: what it holds is measured once that is over. */
async function settled(dialog: Locator): Promise<void> {
  await expect(dialog).toBeVisible();
  await dialog.evaluate(async (el) => {
    await Promise.all(el.getAnimations({ subtree: true }).map((animation) => animation.finished));
  });
}

/** The page is no wider than the window. */
async function expectPageFits(page: Page, label: string): Promise<void> {
  const widths = await page.evaluate(() => ({
    client: document.documentElement.clientWidth,
    scroll: document.documentElement.scrollWidth,
  }));
  expect(widths.scroll, `${label}: page scrollWidth`).toBeLessThanOrEqual(widths.client);
}

/**
 * The dialog and every box in it that scrolls are no wider than they are
 * drawn, and every field lies within the dialog.
 */
async function expectBoxFits(box: Locator, label: string): Promise<void> {
  const report = await box.evaluate((root, selector) => {
    const wide: string[] = [];
    const name = (el: Element): string =>
      el.getAttribute('data-testid') ?? (el.id || el.tagName.toLowerCase());
    for (const el of [root, ...root.querySelectorAll('*')]) {
      const style = getComputedStyle(el);
      const scrolls = ['auto', 'scroll'].includes(style.overflowY) || el === root;
      if (!scrolls || style.display === 'none') continue;
      if (el.scrollWidth > el.clientWidth + 1) {
        wide.push(`${name(el)} (${el.scrollWidth} > ${el.clientWidth})`);
      }
    }
    const edge = root.getBoundingClientRect();
    const outside: string[] = [];
    for (const field of root.querySelectorAll(selector)) {
      const rect = field.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      if (rect.left < edge.left - 0.5 || rect.right > edge.right + 0.5) {
        outside.push(`${name(field)} (${Math.round(rect.left)}..${Math.round(rect.right)})`);
      }
    }
    return { wide, outside };
  }, FIELDS);
  expect(report.wide, `${label}: boxes wider than drawn`).toEqual([]);
  expect(report.outside, `${label}: fields past the dialog's edges`).toEqual([]);
}

/** Every field shown in `box` has text of 16px or more. */
async function expectFieldsZoomFree(box: Locator, label: string): Promise<void> {
  const small = await box.evaluate((root, selector) => {
    const out: string[] = [];
    for (const field of root.querySelectorAll<HTMLElement>(selector)) {
      const rect = field.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      const px = Number.parseFloat(getComputedStyle(field).fontSize);
      if (px < 16) {
        const id =
          field.dataset.testid ?? field.getAttribute('aria-label') ?? (field.id || field.tagName);
        out.push(`${id} (${px}px)`);
      }
    }
    return out;
  }, FIELDS);
  expect(small, `${label}: fields under 16px`).toEqual([]);
}

/** Each field is at least a finger high. */
async function expectTouchHigh(fields: Locator[], label: string): Promise<void> {
  for (const field of fields) {
    await expect(field, label).toBeVisible();
    const box = await field.boundingBox();
    expect(box?.height ?? 0, `${label}: ${String(field)} height`).toBeGreaterThanOrEqual(TOUCH);
  }
}

/** The two fields do not cover each other. */
async function expectApart(first: Locator, second: Locator, label: string): Promise<void> {
  const a = await first.boundingBox();
  const b = await second.boundingBox();
  if (!a || !b) throw new Error(`${label}: a field is not drawn`);
  const overlaps =
    a.x < b.x + b.width - 0.5 &&
    b.x < a.x + a.width - 0.5 &&
    a.y < b.y + b.height - 0.5 &&
    b.y < a.y + a.height - 0.5;
  expect(overlaps, `${label}: the two fields overlap`).toBe(false);
}

/** The room a select keeps at its end for its arrow (`pr-8`, and app.css on iOS). */
const ARROW_ROOM = 32;

/** Every select shown in `box` keeps the room for its arrow. */
async function expectArrowRoom(box: Locator, label: string): Promise<void> {
  const tight = await box.evaluate((root, least) => {
    const out: string[] = [];
    for (const select of root.querySelectorAll<HTMLSelectElement>('select')) {
      const rect = select.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      const room = Number.parseFloat(getComputedStyle(select).paddingInlineEnd);
      if (room < least)
        out.push(
          `${select.getAttribute('aria-label') || select.dataset.slot || select.id} (${room}px)`,
        );
    }
    return out;
  }, ARROW_ROOM);
  expect(tight, `${label}: selects with less than ${ARROW_ROOM}px for the arrow`).toEqual([]);
}

/** What the preview's backend offers for a board that names its due date (src/app/backend.ts). */
interface DueBackend {
  workspaces(): Promise<{ id: string }[]>;
  boards(workspaceId: string): Promise<{ id: string }[]>;
  views(boardId: string): Promise<{ id: string }[]>;
  cards(boardId: string): Promise<{ id: string }[]>;
  container(id: string): Promise<{
    cardProperties: { id: string; type: string; options?: { id: string }[] }[];
  }>;
  patchContainer(id: string, patch: object): Promise<unknown>;
}
type WithDue = { fvociDev: { backend: DueBackend } };

/**
 * Opens a card of the first board with a date and a select, makes the date
 * the board's due date beside a rule of done, so that the card may repeat,
 * and returns the card's date, which opens its picker. The backend in memory
 * starts again on a new page: the rule is given once the card is open.
 */
async function openRepeatableCard(page: Page): Promise<Locator> {
  const place = await page.evaluate(async () => {
    const { backend } = (window as unknown as WithDue).fvociDev;
    const [workspace] = await backend.workspaces();
    for (const { id } of await backend.boards(workspace?.id ?? '')) {
      const { cardProperties } = await backend.container(id);
      const due = cardProperties.find((prop) => prop.type === 'date');
      const done = cardProperties.find((prop) => prop.type === 'select' && prop.options?.length);
      const [view] = await backend.views(id);
      const [card] = await backend.cards(id);
      const optionId = done?.options?.[0]?.id;
      if (!due || !done || !optionId || !view || !card) continue;
      return { id, viewId: view.id, cardId: card.id, dueId: due.id, doneId: done.id, optionId };
    }
    throw new Error('no board has a date and a select to repeat by');
  });
  await page.goto(boardPath(place.id, place.viewId, place.cardId));
  const card = page.getByTestId('card-dialog');
  await settled(card);
  await page.evaluate(async ({ id, dueId, doneId, optionId }) => {
    await (window as unknown as WithDue).fvociDev.backend.patchContainer(id, {
      dueDatePropertyId: dueId,
      doneWhen: { kind: 'option', propertyId: doneId, optionIds: [optionId] },
    });
  }, place);
  return card.locator(`[data-property="${place.dueId}"] [data-slot="property-date"]`).first();
}

/** A course of one chapter and a unit, of which the reader is the only member. */
async function seedCourse(page: Page): Promise<{ courseId: string; unitId: string }> {
  return page.evaluate(async (workspaceId) => {
    const { backend } = (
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
    const course = await backend.course.createCourse(workspaceId, {
      title: '분산 시스템과 모바일 양식의 아주 긴 강의 제목',
      visibility: 'open',
    });
    const chapter = await backend.course.createUnit(course.id, {
      kind: 'chapter',
      title: '1장',
    });
    const unit = await backend.course.createUnit(course.id, {
      kind: 'unit',
      parentId: chapter.id,
      title: '논리 시계와 벡터 시계',
    });
    return { courseId: course.id, unitId: unit.id };
  }, WORKSPACE);
}

async function showTree(page: Page): Promise<void> {
  const opener = page.getByTestId('open-unit-tree');
  await expect
    .poll(async () => {
      if ((await opener.isVisible()) && (await opener.getAttribute('aria-expanded')) !== 'true') {
        await opener.click();
      }
      return page.getByTestId('open-course-schedule').isVisible();
    })
    .toBe(true);
}

/** Opens the first view of the board shown now that is of `viewType`, by its address. */
async function openViewOfType(page: Page, viewType: 'board' | 'table'): Promise<void> {
  const boardId = /\/boards\/([^/]+)/u.exec(page.url())?.[1] ?? '';
  const viewId = await page.evaluate(
    async ([board, type]) => {
      const { backend } = (
        window as unknown as {
          fvociDev: {
            backend: {
              views(boardId: string): Promise<{ id: string; fields: { viewType: string } }[]>;
            };
          };
        }
      ).fvociDev;
      const views = await backend.views(board);
      return views.find((view) => view.fields.viewType === type)?.id;
    },
    [boardId, viewType] as const,
  );
  if (!viewId) throw new Error(`the board has no ${viewType} view`);
  await page.goto(boardPath(boardId, viewId));
  await expect(page.getByTestId('board-page')).toBeVisible();
}

for (const width of [390, 360]) {
  test.describe(`${width}x660`, () => {
    test.use({ viewport: { width, height: 660 }, screen: { width, height: 660 } });

    test('the course meeting and schedule dialogs and the unit schedule fit and take a finger', async ({
      page,
    }) => {
      await comfortable(page);
      await openApp(page);
      const seeded = await seedCourse(page);
      await goInside(page, `/w/${WORKSPACE}/courses/${seeded.courseId}/${seeded.unitId}`);
      await expect(page.getByTestId('unit-view')).toBeVisible();
      await expectPageFits(page, 'course unit');

      // The unit's own schedule: its amount and the unit it is counted in, its dates.
      await chooseFromMenu(page, page.getByTestId('unit-menu'), 'schedule');
      await page.getByTestId('unit-amount-add').click();
      const controls = page.getByTestId('unit-schedule-controls');
      await expectTouchHigh(
        [
          controls.getByTestId('unit-amount-input'),
          controls.getByTestId('unit-amount-unit-select'),
          controls.getByTestId('unit-shared-date-input'),
          controls.getByTestId('unit-my-date-input'),
        ],
        'unit schedule',
      );
      await expectFieldsZoomFree(controls, 'unit schedule');
      await expectApart(
        controls.getByTestId('unit-amount-input'),
        controls.getByTestId('unit-amount-unit-select'),
        'unit amount and its unit',
      );
      await expectPageFits(page, 'unit schedule');
      // Turned on its side the window is `md` wide, where a mouse gets 14px: a finger keeps 16px.
      await page.setViewportSize(LANDSCAPE);
      await expectFieldsZoomFree(controls, 'unit schedule, landscape');
      await expectPageFits(page, 'unit schedule, landscape');
      await page.setViewportSize({ width, height: 660 });
      await page.getByTestId('unit-amount-cancel').click();

      // The meeting dialog: a date beside a time, a presenter beside a host.
      await topBar(page).getByTestId('bar-menu').click();
      await page.locator('[data-action="add-meeting"]').click();
      const meeting = page.getByTestId('course-meeting-dialog');
      await settled(meeting);
      const date = meeting.getByTestId('meeting-date-input');
      const time = meeting.getByTestId('meeting-time-input');
      const presenter = meeting.getByTestId('meeting-presenter-select');
      const host = meeting.getByTestId('meeting-host-select');
      await expectTouchHigh([date, time, presenter, host], 'meeting dialog');
      await expectApart(date, time, 'meeting date and time');
      await expectApart(presenter, host, 'meeting presenter and host');
      await expectFieldsZoomFree(meeting, 'meeting dialog');
      await expectBoxFits(meeting, 'meeting dialog');
      await expectPageFits(page, 'meeting dialog');
      await page.setViewportSize(LANDSCAPE);
      await expectFieldsZoomFree(meeting, 'meeting dialog, landscape');
      await expectBoxFits(meeting, 'meeting dialog, landscape');
      await expectPageFits(page, 'meeting dialog, landscape');
      await page.setViewportSize({ width, height: 660 });
      await meeting.getByTestId('close-meeting-dialog').click();
      await expect(meeting).toBeHidden();

      // The schedule dialog: a start beside a target, then the date to spread from.
      await showTree(page);
      await page.getByTestId('open-course-schedule').click();
      const schedule = page.getByTestId('course-schedule-dialog');
      await settled(schedule);
      const start = schedule.getByTestId('schedule-start-date');
      const target = schedule.getByTestId('schedule-target-date');
      await expectTouchHigh(
        [start, target, schedule.getByTestId('schedule-from-date')],
        'schedule dialog',
      );
      await expectApart(start, target, 'schedule start and target');
      await expectFieldsZoomFree(schedule, 'schedule dialog');
      await expectBoxFits(schedule, 'schedule dialog');
      await expectPageFits(page, 'schedule dialog');
    });

    test('the time entry form keeps its start and end apart and a finger high', async ({
      page,
    }) => {
      await comfortable(page);
      await openApp(page);
      await showSidebar(page);
      await sidebar(page).getByTestId('open-my-time').click();
      await expect(page.getByTestId('my-time-screen')).toBeVisible();
      await expectPageFits(page, 'my time');
      await page.getByTestId('time-add-button').click();
      const dialog = page.getByTestId('time-entry-dialog');
      await settled(dialog);
      const started = dialog.getByTestId('time-form-started-at');
      const ended = dialog.getByTestId('time-form-ended-at');
      await expectTouchHigh(
        [
          dialog.getByTestId('time-form-duration'),
          started,
          ended,
          dialog.getByTestId('time-form-submit'),
        ],
        'time entry',
      );
      await expectApart(started, ended, 'time entry start and end');
      await expectFieldsZoomFree(dialog, 'time entry');
      await expectBoxFits(dialog, 'time entry');
      await expectPageFits(page, 'time entry');
      await page.setViewportSize(LANDSCAPE);
      await expectFieldsZoomFree(dialog, 'time entry, landscape');
      await expectBoxFits(dialog, 'time entry, landscape');
      await expectPageFits(page, 'time entry, landscape');
    });

    test('the sharing dialog keeps its roles and its link in reach', async ({ page }) => {
      await comfortable(page);
      await openApp(page);
      await pressInBar(page, 'share');
      const share = page.getByTestId('share-dialog');
      await settled(share);
      const roles = share.locator('select');
      await expect(roles.first()).toBeVisible();
      await expectTouchHigh([roles.first()], 'share dialog');
      await expectFieldsZoomFree(share, 'share dialog');
      await expectBoxFits(share, 'share dialog');
      await expectPageFits(page, 'share dialog');
      await page.setViewportSize(LANDSCAPE);
      await expectFieldsZoomFree(share, 'share dialog, landscape');
      await expectArrowRoom(share, 'share dialog, landscape');
      await expectBoxFits(share, 'share dialog, landscape');
      await expectPageFits(page, 'share dialog, landscape');
    });

    test("a card's due date keeps room for the arrows of its time and repeat in a sheet", async ({
      page,
    }) => {
      await comfortable(page);
      await openApp(page);
      await (await openRepeatableCard(page)).click();
      // A phone gets the picker as a bottom sheet, not as a popover.
      const sheet = page.locator('[data-presentation="sheet"]');
      await settled(sheet);
      await sheet.locator('[data-slot="date-picker"] [data-value$="-15"]').first().click();
      const withTime = sheet.getByRole('switch', { name: '시각 포함' });
      if ((await withTime.getAttribute('aria-checked')) !== 'true') await withTime.click();
      // Korean writes hours with 오전 and 오후: a period, an hour and a minute in one row.
      const time = sheet.locator('[data-slot="time-fields"]').first();
      await expect(time.locator('select')).toHaveCount(3);
      await sheet.locator('[data-slot="recurrence"] select').first().selectOption('custom');
      await expect(sheet.locator('[data-slot="recurrence-own"] select')).toHaveCount(2);
      await expect(sheet.locator('[data-slot="recurrence-mode"]')).toBeVisible();

      await expectArrowRoom(sheet, 'due date sheet');
      await expectTouchHigh(await time.locator('select').all(), 'due date sheet, time');
      await expectFieldsZoomFree(sheet, 'due date sheet');
      await expectBoxFits(sheet, 'due date sheet');
      await expectPageFits(page, 'due date sheet');
    });

    test("the graph's search takes 16px and a finger, upright and on its side", async ({
      page,
    }) => {
      await comfortable(page);
      await openApp(page);
      await goInside(page, `/w/${WORKSPACE}/graph`);
      const graph = page.getByTestId('graph-page');
      const search = graph.getByTestId('graph-search');
      await expect(search).toBeVisible();
      await expectTouchHigh([search], 'graph search');
      await expectFieldsZoomFree(graph, 'graph');
      await expectArrowRoom(graph, 'graph');
      await expectPageFits(page, 'graph');
      await page.setViewportSize(LANDSCAPE);
      await expectFieldsZoomFree(graph, 'graph, landscape');
      await expectPageFits(page, 'graph, landscape');
    });

    test('the table and kanban views of a board stay within the window', async ({ page }) => {
      await comfortable(page);
      await openApp(page);
      await openViewOfType(page, 'board');
      await expect(page.getByTestId('kanban')).toBeVisible();
      await expectPageFits(page, 'kanban');
      await openViewOfType(page, 'table');
      const table = page.getByTestId('table');
      await expect(table).toBeVisible();
      await expectPageFits(page, 'table');
      // The table scrolls sideways in its own box, not the page.
      const sideways = await table.evaluate((el) => {
        let box: Element | null = el;
        while (box && !['auto', 'scroll'].includes(getComputedStyle(box).overflowX)) {
          box = box.parentElement;
        }
        return box ? box.scrollWidth > box.clientWidth : false;
      });
      expect(sideways, 'the table scrolls sideways in a box of its own').toBe(true);
      await page.setViewportSize(LANDSCAPE);
      await expectPageFits(page, 'table, landscape');
    });
  });
}
