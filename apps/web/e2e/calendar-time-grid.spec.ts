/**
 * End-to-end tests for the Day and Week Time-Grid calendar views:
 * - Switching to Week Time-Grid (7-day desktop / 3-day mobile) and Day Time-Grid (1-day),
 *   persistence on reload, stepping prev/next/today, and zero overflow at 390x844.
 * - Initial scroll position at 08:00, live red current-time line, pinned all-day strip,
 *   default 1-hour timed blocks, and side-by-side non-overlapping columns.
 * - Click & drag slot creation, block drag move, bottom-handle resize, Undo, read-only guard,
 *   and DayPicker All-day <-> Timed conversion.
 */
import { expect, test, type Locator, type Page, type TestInfo } from '@playwright/test';

import {
  CALENDAR_PAGE,
  calendar,
  dayButton,
  dueOf,
  listOf,
  openCalendar,
  setDates,
  wide,
} from './calendar.support.ts';
import { dialog, Finger, pointOn, undo } from './kanban.support.ts';

test.use(CALENDAR_PAGE);

const timeGrid = (page: Page): Locator => page.getByTestId('time-grid');
const timeScroll = (page: Page): Locator => page.getByTestId('timegrid-scroll');
const column = (page: Page, date: string): Locator =>
  timeGrid(page).locator(`[data-time-column="${date}"]`);
const block = (page: Page, title: string): Locator =>
  timeGrid(page).locator('[data-time-block]').filter({ hasText: title });

async function openTimeGrid(
  page: Page,
  info: TestInfo,
  mode: 'week-time' | 'day-time',
): Promise<void> {
  if (wide(info)) {
    await page.getByTestId('calendar-scale').locator(`[data-scale="${mode}"]`).click();
  } else {
    const toggle = page.getByTestId('calendar-timegrid-toggle');
    await toggle.click();
    if (mode === 'day-time') {
      await page.getByTestId('timegrid-density').locator('[data-density="1"]').click();
    }
  }
  await expect(calendar(page)).toHaveAttribute('data-scale', mode);
  await expect(timeGrid(page)).toBeVisible();
}

test('switches to week and day time-grid, scrolls to 08:00, shows now line, and remembers scale on reload', async ({
  page,
}, info) => {
  await openCalendar(page, info);
  await openTimeGrid(page, info, 'week-time');

  // Wide shows 7 days, narrow adapts automatically to 3 days.
  await expect(timeGrid(page)).toHaveAttribute('data-days', wide(info) ? '7' : '3');
  // Initial scroll sits at 08:00 (480px).
  await expect.poll(() => timeScroll(page).evaluate((el) => Math.round(el.scrollTop))).toBe(480);

  // Current time (2026-11-10 01:00 in Seoul -> 60 min) shows red horizontal indicator.
  const nowLine = page.getByTestId('timegrid-now');
  await expect(nowLine).toHaveAttribute('data-minute', '60');

  // All-day card (`Open a card` on Nov 12) stays pinned in the all-day strip;
  // timed card (`Write in the body` at 08:00 on Nov 10, no `to`) renders a 1-hour block (480..540).
  await expect(page.getByTestId('timegrid-allday')).toContainText('Open a card');
  const timed = block(page, 'Write in the body');
  await expect(timed).toHaveAttribute('data-start-min', '480');
  await expect(timed).toHaveAttribute('data-end-min', '540');

  // Scale persists across reload.
  await page.reload();
  await expect(calendar(page)).toHaveAttribute('data-scale', 'week-time');
  await expect(timeGrid(page)).toBeVisible();

  // Switch to Day time-grid (1 day) and step forward/back/today.
  await openTimeGrid(page, info, 'day-time');
  await expect(timeGrid(page)).toHaveAttribute('data-days', '1');
  await expect(calendar(page)).toHaveAttribute('data-selected', '2026-11-10');
  await page.getByTestId('calendar-next').click();
  await expect(calendar(page)).toHaveAttribute('data-selected', '2026-11-11');
  await page.getByTestId('calendar-today').click();
  await expect(calendar(page)).toHaveAttribute('data-selected', '2026-11-10');
});

test('splits overlapping timed blocks side-by-side without horizontal collision', async ({
  page,
}, info) => {
  await openCalendar(page, info);
  await setDates(page, {
    // 09:00–10:30, 09:30–11:00, and 09:00–10:00 in Asia/Seoul on 2026-11-10.
    'Open a card': {
      from: Date.parse('2026-11-10T00:00:00Z'),
      to: Date.parse('2026-11-10T01:30:00Z'),
    },
    'Write in the body': {
      from: Date.parse('2026-11-10T00:30:00Z'),
      to: Date.parse('2026-11-10T02:00:00Z'),
    },
    'Keep your documents in a wiki': {
      from: Date.parse('2026-11-10T00:00:00Z'),
      to: Date.parse('2026-11-10T01:00:00Z'),
    },
  });
  await openTimeGrid(page, info, 'day-time');

  const first = await block(page, 'Open a card').boundingBox();
  const second = await block(page, 'Write in the body').boundingBox();
  const third = await block(page, 'Keep your documents in a wiki').boundingBox();
  if (!first || !second || !third) throw new Error('overlapping blocks not measured');

  const [b0, b1, b2] = [first, second, third].sort((a, b) => a.x - b.x);
  if (!b0 || !b1 || !b2) throw new Error('expected 3 sorted boxes');
  expect(b0.x + b0.width).toBeLessThanOrEqual(b1.x + 1);
  expect(b1.x + b1.width).toBeLessThanOrEqual(b2.x + 1);
});

test.describe('pointer drag, resize, slot create, and read-only guard', () => {
  test.skip(({ hasTouch }) => hasTouch, 'pointer mouse drag tests run on desktop project');

  test('click & drag on empty time slots creates timed cards and undo removes them', async ({
    page,
  }, info) => {
    await openCalendar(page, info);
    await openTimeGrid(page, info, 'week-time');

    const col11 = column(page, '2026-11-11');
    const colBox = await col11.boundingBox();
    if (!colBox) throw new Error('missing column 2026-11-11');

    // Drag vertically from 10:00 (600px) to 11:30 (690px) -> 10:00–11:30 Seoul.
    const x = colBox.x + colBox.width / 2;
    await page.mouse.move(x, colBox.y + 600);
    await page.mouse.down();
    await page.mouse.move(x, colBox.y + 688, { steps: 10 });
    await expect(page.getByTestId('timegrid-preview')).toHaveAttribute(
      'data-preview-kind',
      'create',
    );
    await page.mouse.up();

    await expect(dialog(page)).toBeVisible();
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');
    await expect(dialog(page)).toBeHidden();

    // Verify stored timed range is 10:00–11:30 Seoul (01:00Z–02:30Z).
    expect(await dueOf(page, '')).toEqual({
      from: Date.parse('2026-11-11T01:00:00Z'),
      to: Date.parse('2026-11-11T02:30:00Z'),
    });

    await undo(page);
    await expect(column(page, '2026-11-11').locator('[data-time-block]')).toHaveCount(0);
  });

  test('drags a timed block across days/times and resizes via its bottom handle with undo', async ({
    page,
  }, info) => {
    await openCalendar(page, info);
    await setDates(page, {
      // 09:00–10:00 Seoul on 2026-11-10.
      'Write in the body': {
        from: Date.parse('2026-11-10T00:00:00Z'),
        to: Date.parse('2026-11-10T01:00:00Z'),
      },
    });
    await openTimeGrid(page, info, 'week-time');

    const card = block(page, 'Write in the body');
    const cardBox = await card.boundingBox();
    const col11 = await column(page, '2026-11-11').boundingBox();
    if (!cardBox || !col11) throw new Error('missing block or column');

    // Drag block from Nov 10 09:00 to Nov 11 11:00 (grab near middle: +30px -> target 690px).
    await page.mouse.move(cardBox.x + cardBox.width / 2, cardBox.y + 30);
    await page.mouse.down();
    await page.mouse.move(col11.x + col11.width / 2, col11.y + 690, { steps: 12 });
    await expect(page.getByTestId('timegrid-preview')).toHaveAttribute('data-preview-kind', 'move');
    await page.mouse.up();

    await expect
      .poll(() => dueOf(page, 'Write in the body'))
      .toEqual({
        from: Date.parse('2026-11-11T02:00:00Z'),
        to: Date.parse('2026-11-11T03:00:00Z'),
      });

    // Resize bottom handle down by 1.5 hours (to 13:30 Seoul = 810px).
    const movedBlock = block(page, 'Write in the body');
    await movedBlock.hover();
    const handle = movedBlock.locator('[data-time-resize]');
    const handleBox = await handle.boundingBox();
    if (!handleBox) throw new Error('missing resize handle');

    await page.mouse.move(handleBox.x + handleBox.width / 2, handleBox.y + handleBox.height / 2);
    await page.mouse.down();
    await page.mouse.move(col11.x + col11.width / 2, col11.y + 810, { steps: 10 });
    await expect(page.getByTestId('timegrid-preview')).toHaveAttribute(
      'data-preview-kind',
      'resize',
    );
    await page.mouse.up();

    await expect
      .poll(() => dueOf(page, 'Write in the body'))
      .toEqual({
        from: Date.parse('2026-11-11T02:00:00Z'),
        to: Date.parse('2026-11-11T04:30:00Z'),
      });

    // Undo restores pre-resize 11:00–12:00.
    await undo(page);
    await expect
      .poll(() => dueOf(page, 'Write in the body'))
      .toEqual({
        from: Date.parse('2026-11-11T02:00:00Z'),
        to: Date.parse('2026-11-11T03:00:00Z'),
      });
  });

  test('read-only viewer sees no resize handles and cannot create or drag blocks', async ({
    page,
  }, info) => {
    await openCalendar(page, info);
    await openTimeGrid(page, info, 'week-time');
    await expect(block(page, 'Write in the body').locator('[data-time-resize]')).toHaveCount(1);

    await page.evaluate(() => {
      const board = (
        window as unknown as {
          fvociDev: { workspace: { board: { members: Record<string, unknown>[] } } };
        }
      ).fvociDev.workspace.board;
      board.members = board.members.map((member) => ({ ...member, role: 'viewer' }));
    });

    await expect(timeGrid(page).locator('[data-time-resize]')).toHaveCount(0);
    const col11 = await column(page, '2026-11-11').boundingBox();
    if (!col11) throw new Error('missing column');
    await page.mouse.click(col11.x + col11.width / 2, col11.y + 600);
    await expect(dialog(page)).toHaveCount(0);
  });

  test('Escape cancels block move, resize, and empty-slot create drags cleanly', async ({
    page,
  }, info) => {
    await openCalendar(page, info);
    const initial = {
      from: Date.parse('2026-11-10T00:00:00Z'), // 09:00 Seoul
      to: Date.parse('2026-11-10T01:00:00Z'), // 10:00 Seoul
    };
    await setDates(page, { 'Write in the body': initial });
    await openTimeGrid(page, info, 'week-time');

    const card = block(page, 'Write in the body');
    const cardBox = await card.boundingBox();
    const col11 = await column(page, '2026-11-11').boundingBox();
    if (!cardBox || !col11) throw new Error('missing block or column');

    // 1. Escape cancels move drag.
    await page.mouse.move(cardBox.x + cardBox.width / 2, cardBox.y + 30);
    await page.mouse.down();
    await page.mouse.move(col11.x + col11.width / 2, col11.y + 690, { steps: 8 });
    await expect(page.getByTestId('timegrid-preview')).toHaveAttribute('data-preview-kind', 'move');
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('timegrid-preview')).toHaveCount(0);
    await page.mouse.up();
    expect(await dueOf(page, 'Write in the body')).toEqual(initial);

    // 2. Escape cancels resize drag.
    await card.hover();
    const handleBox = await card.locator('[data-time-resize]').boundingBox();
    if (!handleBox) throw new Error('missing resize handle');
    await page.mouse.move(handleBox.x + handleBox.width / 2, handleBox.y + handleBox.height / 2);
    await page.mouse.down();
    await page.mouse.move(handleBox.x + handleBox.width / 2, handleBox.y + 90, { steps: 8 });
    await expect(page.getByTestId('timegrid-preview')).toHaveAttribute(
      'data-preview-kind',
      'resize',
    );
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('timegrid-preview')).toHaveCount(0);
    await page.mouse.up();
    expect(await dueOf(page, 'Write in the body')).toEqual(initial);

    // 3. Escape cancels empty-slot create drag without opening a card dialog.
    const x = col11.x + col11.width / 2;
    await page.mouse.move(x, col11.y + 600);
    await page.mouse.down();
    await page.mouse.move(x, col11.y + 720, { steps: 8 });
    await expect(page.getByTestId('timegrid-preview')).toHaveAttribute(
      'data-preview-kind',
      'create',
    );
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('timegrid-preview')).toHaveCount(0);
    await page.mouse.up();
    await expect(dialog(page)).toHaveCount(0);
  });

  test('supports Timed <-> All-day drag symmetry and overnight continuation-segment drags', async ({
    page,
  }, info) => {
    await openCalendar(page, info);
    const timedRange = {
      from: Date.parse('2026-11-10T00:00:00Z'), // 09:00 Seoul
      to: Date.parse('2026-11-10T01:00:00Z'), // 10:00 Seoul
    };
    await setDates(page, { 'Write in the body': timedRange });
    await openTimeGrid(page, info, 'week-time');

    // Timed -> All-day: drag timed block onto Nov 11 all-day cell.
    const timedCard = block(page, 'Write in the body');
    const timedStart = await pointOn(timedCard);
    const allDay11 = await pointOn(
      page.getByTestId('timegrid-allday').locator('[data-day="2026-11-11"]'),
    );
    await page.mouse.move(timedStart.x, timedStart.y);
    await page.mouse.down();
    await page.mouse.move(allDay11.x, allDay11.y, { steps: 12 });
    await expect(
      page.getByTestId('timegrid-allday').locator('[data-day="2026-11-11"]'),
    ).toHaveAttribute('data-drop', '');
    await page.mouse.up();

    await expect.poll(() => dueOf(page, 'Write in the body')).toEqual({ from: '2026-11-11' });
    await expect(page.getByTestId('timegrid-allday')).toContainText('Write in the body');

    // Undo restores the timed range in one step.
    await undo(page);
    await expect.poll(() => dueOf(page, 'Write in the body')).toEqual(timedRange);

    // All-day -> Timed: drag all-day bar `Open a card` (Nov 12) down onto Nov 11 10:00.
    const allDayBar = page
      .getByTestId('timegrid-allday')
      .locator('[data-bar]')
      .filter({ hasText: 'Open a card' });
    const barStart = await pointOn(allDayBar);
    const col11 = await column(page, '2026-11-11').boundingBox();
    if (!col11) throw new Error('missing column 2026-11-11');
    await page.mouse.move(barStart.x, barStart.y);
    await page.mouse.down();
    await page.mouse.move(col11.x + col11.width / 2, col11.y + 605, { steps: 12 });
    await expect(page.getByTestId('timegrid-preview')).toHaveAttribute('data-preview-kind', 'move');
    await page.mouse.up();

    await expect
      .poll(() => dueOf(page, 'Open a card'))
      .toEqual({
        from: Date.parse('2026-11-11T01:00:00Z'), // 10:00 Seoul
        to: Date.parse('2026-11-11T02:00:00Z'), // 11:00 Seoul
      });
    await undo(page);
    await expect.poll(() => dueOf(page, 'Open a card')).toEqual({ from: '2026-11-12' });

    // Overnight continuation segment drag: Nov 10 22:00 – Nov 11 06:00 Seoul.
    await setDates(page, {
      'Write in the body': {
        from: Date.parse('2026-11-10T13:00:00Z'), // Nov 10 22:00 Seoul
        to: Date.parse('2026-11-10T21:00:00Z'), // Nov 11 06:00 Seoul
      },
    });
    await timeScroll(page).evaluate((el) => {
      el.scrollTop = 0;
    });
    const contBlock = column(page, '2026-11-11')
      .locator('[data-time-block]')
      .filter({ hasText: 'Write in the body' });
    const contBox = await contBlock.boundingBox();
    const col12 = await column(page, '2026-11-12').boundingBox();
    if (!contBox || !col12) throw new Error('missing continuation segment or Nov 12 column');

    // Grab Nov 11 continuation at 02:00 (120px) and move to Nov 12 03:00 (180px) -> Nov 11 23:00–Nov 12 07:00.
    await page.mouse.move(contBox.x + contBox.width / 2, contBox.y + 120);
    await page.mouse.down();
    await page.mouse.move(col12.x + col12.width / 2, col12.y + 180, { steps: 12 });
    const preview = page.getByTestId('timegrid-preview');
    await expect(preview).toHaveAttribute('data-start-min', '0');
    await expect(preview).toHaveAttribute('data-end-min', '420');
    await page.mouse.up();

    await expect
      .poll(() => dueOf(page, 'Write in the body'))
      .toEqual({
        from: Date.parse('2026-11-11T14:00:00Z'), // Nov 11 23:00 Seoul
        to: Date.parse('2026-11-11T22:00:00Z'), // Nov 12 07:00 Seoul
      });
  });

  test('drags an undated card onto the time grid and fades the undated drawer during any active drag', async ({
    page,
  }, info) => {
    await openCalendar(page, info);
    await openTimeGrid(page, info, 'week-time');
    await page.getByTestId('calendar-undated').click();
    const panel = page.getByTestId('undated-panel');
    await expect(panel).toBeVisible();

    // Dragging an empty slot (non-focusable) while the undated drawer is open fades the drawer.
    const col10 = await column(page, '2026-11-10').boundingBox();
    if (!col10) throw new Error('missing column 2026-11-10');
    const colX = col10.x + col10.width / 2;
    await page.mouse.move(colX, col10.y + 600);
    await page.mouse.down();
    await page.mouse.move(colX, col10.y + 690, { steps: 8 });
    await expect(page.getByTestId('timegrid-preview')).toHaveAttribute(
      'data-preview-kind',
      'create',
    );
    await expect(panel).toHaveClass(/opacity-30/);
    await page.keyboard.press('Escape');
    await page.mouse.up();
    await expect(panel).not.toHaveClass(/opacity-30/);

    // Drag first undated card onto Nov 10 at 11:00 (660px).
    const line = panel.locator('[data-card]').first();
    const title = ((await line.locator('a [data-title]').first().textContent()) ?? '').trim();
    const start = await pointOn(line.locator('a').first());
    await page.mouse.move(start.x, start.y);
    await page.mouse.down();
    await page.mouse.move(col10.x + col10.width / 2, col10.y + 665, { steps: 12 });
    await expect(panel).toHaveClass(/opacity-30/);
    await expect(page.getByTestId('timegrid-preview')).toHaveAttribute('data-preview-kind', 'move');
    await page.mouse.up();

    await expect
      .poll(() => dueOf(page, title))
      .toEqual({
        from: Date.parse('2026-11-10T02:00:00Z'), // 11:00 Seoul
        to: Date.parse('2026-11-10T03:00:00Z'), // 12:00 Seoul
      });
    await undo(page);
    await expect.poll(() => dueOf(page, title)).toBeNull();
  });

  test('keyboard user opens TimeGridBlock menu via Shift+F10', async ({ page }, info) => {
    await openCalendar(page, info);
    await openTimeGrid(page, info, 'week-time');

    const link = block(page, 'Write in the body').locator('a');
    await link.focus();
    await page.keyboard.press('Shift+F10');
    await page.locator('[data-action="change-date"]').click();
    await expect(page.getByTestId('day-picker')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('day-picker')).toBeHidden();
  });
});

test.describe('touch scroll vs long-press drag on time grid', () => {
  test.skip(({ hasTouch }) => !hasTouch, 'touch tests run on touch-enabled projects');

  test('vertical finger swipe scrolls the time grid cleanly without creating or dragging', async ({
    page,
  }, info) => {
    await openCalendar(page, info);
    await setDates(page, {
      'Write in the body': {
        from: Date.parse('2026-11-10T00:00:00Z'), // 09:00 Seoul
        to: Date.parse('2026-11-10T01:00:00Z'), // 10:00 Seoul
      },
    });
    await openTimeGrid(page, info, 'day-time');

    const finger = await Finger.on(page);
    const scrollBox = await timeScroll(page).boundingBox();
    if (!scrollBox) throw new Error('missing timegrid-scroll');

    // Quick vertical swipe scrolls the grid without showing a preview or creating a card.
    const beforeScroll = await timeScroll(page).evaluate((el) => el.scrollTop);
    const swipeX = scrollBox.x + scrollBox.width * 0.6;
    await finger.down({ x: swipeX, y: scrollBox.y + scrollBox.height * 0.75 });
    await finger.move({ x: swipeX, y: scrollBox.y + scrollBox.height * 0.35 }, 6);
    await finger.up();

    await expect
      .poll(() => timeScroll(page).evaluate((el) => el.scrollTop))
      .toBeGreaterThan(beforeScroll + 40);
    await expect(page.getByTestId('timegrid-preview')).toHaveCount(0);
    await expect(dialog(page)).toHaveCount(0);
  });

  test('long-press drags a timed block on touch devices', async ({ page }, info) => {
    await openCalendar(page, info);
    await setDates(page, {
      'Write in the body': {
        from: Date.parse('2026-11-10T00:00:00Z'), // 09:00 Seoul
        to: Date.parse('2026-11-10T01:00:00Z'), // 10:00 Seoul
      },
    });
    await openTimeGrid(page, info, 'day-time');

    const finger = await Finger.on(page);
    const card = block(page, 'Write in the body');
    await expect(card).toBeVisible();
    const start = await pointOn(card);
    await finger.down(start);
    await expect(page.getByTestId('timegrid-preview')).toHaveAttribute('data-preview-kind', 'move');
    await finger.move({ x: start.x, y: start.y + 120 }, 8);
    await finger.up();

    await expect
      .poll(() => dueOf(page, 'Write in the body'))
      .toEqual({
        from: Date.parse('2026-11-10T02:00:00Z'), // 11:00 Seoul
        to: Date.parse('2026-11-10T03:00:00Z'), // 12:00 Seoul
      });
  });
});

test('DayPicker converts an all-day card to timed and back to all-day', async ({ page }, info) => {
  await openCalendar(page, info);

  // Open `DayPicker` for all-day card `Open a card` (Nov 12) via its day list menu.
  await dayButton(page, '2026-11-12').click();
  const list = listOf(page, info);
  const line = list.locator('[data-card]').filter({ hasText: 'Open a card' });
  await line.hover();
  await line.getByRole('button', { name: 'Card menu: Open a card' }).click();
  await page.locator('[data-action="change-date"]').click();

  const picker = page.getByTestId('day-picker');
  await expect(picker).toBeVisible();
  await expect(page.getByTestId('day-picker-mode-allday')).toHaveAttribute('aria-pressed', 'true');

  // Switch from All-day to Timed (defaults to 09:00–10:00 Seoul) and set 10:00–11:30.
  await page.getByTestId('day-picker-mode-timed').click();
  const startGroup = picker.getByRole('group', { name: 'Start time' });
  const endGroup = picker.getByRole('group', { name: 'End time' });
  await startGroup.getByRole('combobox', { name: 'Hour' }).selectOption('10');
  await endGroup.getByRole('combobox', { name: 'Hour' }).selectOption('11');
  await endGroup.getByRole('combobox', { name: 'Minute' }).selectOption('30');
  await page.getByTestId('day-picker-apply').click();
  await expect(picker).toBeHidden();

  await expect
    .poll(() => dueOf(page, 'Open a card'))
    .toEqual({
      from: Date.parse('2026-11-12T01:00:00Z'),
      to: Date.parse('2026-11-12T02:30:00Z'),
    });

  // Switch to time-grid and verify `Open a card` appears as a timed block (600..690).
  await openTimeGrid(page, info, 'week-time');
  const timed = block(page, 'Open a card');
  await expect(timed).toHaveAttribute('data-start-min', '600');
  await expect(timed).toHaveAttribute('data-end-min', '690');

  // On desktop, also verify converting timed -> all-day directly via the block's menu.
  if (info.project.name === 'desktop') {
    await timed.hover();
    await timed.getByRole('button', { name: 'Card menu: Open a card' }).click();
    await page.locator('[data-action="change-date"]').click();
    await expect(picker).toBeVisible();
    await expect(page.getByTestId('day-picker-mode-timed')).toHaveAttribute('aria-pressed', 'true');
    await page.getByTestId('day-picker-mode-allday').click();
    await page.getByTestId('day-picker-apply').click();
    await expect(picker).toBeHidden();
    await expect.poll(() => dueOf(page, 'Open a card')).toEqual({ from: '2026-11-12' });
    await expect(page.getByTestId('timegrid-allday')).toContainText('Open a card');
  }

  // Undo restores the previous date state in one step.
  await undo(page);
  if (info.project.name === 'desktop') {
    await expect
      .poll(() => dueOf(page, 'Open a card'))
      .toEqual({
        from: Date.parse('2026-11-12T01:00:00Z'),
        to: Date.parse('2026-11-12T02:30:00Z'),
      });
  } else {
    await expect.poll(() => dueOf(page, 'Open a card')).toEqual({ from: '2026-11-12' });
  }
});

test('390x844 mobile adapts cleanly between 3-day and 1-day time-grid with zero horizontal overflow', async ({
  page,
}, info) => {
  test.skip(info.project.name !== 'mobile', 'mobile 390x844 layout test');
  await openCalendar(page, info);
  if (page.viewportSize()?.width !== 390) await page.setViewportSize({ width: 390, height: 844 });

  await openTimeGrid(page, info, 'week-time');
  await expect(timeGrid(page)).toHaveAttribute('data-days', '3');
  for (const scheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflow).toBe(0);
  }
  await page.emulateMedia({ colorScheme: 'light' });

  await page.getByTestId('timegrid-density').locator('[data-density="1"]').click();
  await expect(timeGrid(page)).toHaveAttribute('data-days', '1');
  const overflow1d = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(overflow1d).toBe(0);
});
