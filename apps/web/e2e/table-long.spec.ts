/**
 * A table of 246 rows (the six of "Task table" and 240 more), which draws a
 * window of them (table-window.ts): those near what is in sight, the focus,
 * the row being edited and a drag, and a blank for every run of the others.
 * The headings stay at the top and the totals at the bottom, a row does not
 * move when the window does, a screen reader is told how many rows there are
 * and where each stands, the arrows go from row to row past the window and
 * from the first and last rows to rows not drawn, a title being typed
 * survives being scrolled away, a dragged row is carried
 * past the window to where its gap is, and a range is selected across rows
 * that are not drawn.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { boardPath } from './address.ts';

const MORE = 240;
const ALL = MORE + 6;

interface Dev {
  backend: {
    latency: number;
    workspaces(): Promise<{ id: string }[]>;
    boards(workspaceId: string): Promise<{ id: string; title: string }[]>;
    views(boardId: string): Promise<{ id: string; title: string }[]>;
    cards(
      boardId: string,
    ): Promise<{ id: string; fields: { isTemplate: boolean; order?: string } }[]>;
    createCard(boardId: string, draft: { title: string }): Promise<{ id: string }>;
    patchView(boardId: string, viewId: string, patch: object): Promise<unknown>;
  };
}

interface Opened {
  boardId: string;
  viewId: string;
}

const table = (page: Page): Locator => page.getByTestId('table');
const cardRows = (page: Page): Locator => table(page).locator('[data-nav-row][data-card]');
const rowOf = (page: Page, cardId: string): Locator =>
  table(page).locator(`[data-nav-row][data-card="${cardId}"]`);
const titleCell = (page: Page, cardId: string): Locator =>
  rowOf(page, cardId).locator('[data-kind="title"]');
const scrollTop = (page: Page): Promise<number> =>
  table(page).evaluate((element) => element.scrollTop);
const scrollBy = (page: Page, by: number): Promise<void> =>
  table(page).evaluate((element, down) => {
    element.scrollTop += down;
  }, by);
const top = async (locator: Locator): Promise<number> => (await locator.boundingBox())?.y ?? NaN;

/**
 * The card of the row in the middle of what is in sight, once one is drawn
 * there: a scroll is told of, and the window moves, a frame after it.
 */
async function rowInSight(page: Page): Promise<string> {
  let found: string | undefined;
  await expect
    .poll(async () => {
      found = await table(page).evaluate((element) => {
        const box = element.getBoundingClientRect();
        const y = box.top + box.height / 2;
        const rows = [...element.querySelectorAll<HTMLElement>('[data-nav-row][data-card]')];
        return rows.find((row) => {
          const rect = row.getBoundingClientRect();
          return rect.top <= y && rect.bottom > y;
        })?.dataset.card;
      });
      return found;
    })
    .toBeDefined();
  return found ?? '';
}

/** Goes to an address the app's own way: a reload would make the seed anew. */
async function go(page: Page, address: string): Promise<void> {
  await page.evaluate((to) => {
    history.pushState(null, '', to);
    window.dispatchEvent(new PopStateEvent('popstate'));
  }, address);
}

/**
 * Makes the 240 cards of "Project schedule" while another board is shown,
 * clears the sort of its "Task table", and shows that by the app's own way
 * of going to an address: a reload would make the seed anew.
 */
async function openLong(page: Page): Promise<Opened> {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/');
  await expect(page.getByTestId('board-page')).toBeVisible();
  const found = await page.evaluate(async () => {
    const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
    const [workspace] = await backend.workspaces();
    const boards = await backend.boards(workspace?.id ?? '');
    const boardId = boards.find((board) => board.title === 'Project schedule')?.id ?? '';
    const views = await backend.views(boardId);
    return {
      boardId,
      viewId: views.find((view) => view.title === 'Task table')?.id ?? '',
      elsewhere: boards.find((board) => board.title === 'Issue tracker')?.id ?? '',
    };
  });
  await go(page, boardPath(found.elsewhere));
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as unknown as { fvociDev: { workspace: { board?: { boardId: string } } } })
            .fvociDev.workspace.board?.boardId,
      ),
    )
    .toBe(found.elsewhere);
  await page.evaluate(
    async ({ boardId, viewId, many }) => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      backend.latency = 0;
      for (let at = 0; at < many; at += 1) {
        await backend.createCard(boardId, { title: `Row ${String(at + 1).padStart(3, '0')}` });
      }
      await backend.patchView(boardId, viewId, { updatedFields: { sort: [] } });
    },
    { ...found, many: MORE },
  );
  const opened = { boardId: found.boardId, viewId: found.viewId };
  await go(page, boardPath(opened.boardId, opened.viewId));
  await expect(table(page)).toHaveAttribute('aria-rowcount', String(ALL + 3));
  expect(errors).toEqual([]);
  return opened;
}

/** The cards of the board that are no templates, in its manual order (by place, then id). */
async function storedOrder(page: Page, opened: Opened): Promise<string[]> {
  return page.evaluate(async ({ boardId }) => {
    const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
    const cards = (await backend.cards(boardId)).filter((card) => !card.fields.isTemplate);
    const place = (card: (typeof cards)[number]): string => card.fields.order ?? '';
    cards.sort((a, b) =>
      place(a) === place(b) ? (a.id < b.id ? -1 : 1) : place(a) < place(b) ? -1 : 1,
    );
    return cards.map((card) => card.id);
  }, opened);
}

test.describe('a table of more rows than it draws', () => {
  test('draws some of them, tells how many there are, and keeps its headings and totals in place', async ({
    page,
  }) => {
    await openLong(page);
    const drawn = await cardRows(page).count();
    expect(drawn).toBeGreaterThan(5);
    expect(drawn).toBeLessThan(ALL / 2);
    await expect(table(page).locator('[data-row="header"]')).toHaveAttribute('aria-rowindex', '1');
    await expect(table(page).locator('[data-row="calculations"]')).toHaveAttribute(
      'aria-rowindex',
      String(ALL + 3),
    );
    await expect(cardRows(page).first()).toHaveAttribute('aria-rowindex', '2');

    const headings = table(page).locator('[data-sticky="top"]');
    const totals = table(page).locator('[data-sticky="bottom"]');
    const before = [await headings.boundingBox(), await totals.boundingBox()];
    for (const fraction of [0.3, 0.7]) {
      await table(page).evaluate((element, at) => {
        // Whole pixels: a scroll to a fraction of one may draw what sticks half a pixel off.
        element.scrollTop = Math.round(element.scrollHeight * at);
      }, fraction);
      await expect(rowOf(page, await rowInSight(page))).toBeInViewport();
      expect([await headings.boundingBox(), await totals.boundingBox()]).toEqual(before);
    }
    await table(page).evaluate((element) => {
      element.scrollTop = element.scrollHeight;
    });
    await expect(rowOf(page, await rowInSight(page))).toBeInViewport();
    expect(await headings.boundingBox()).toEqual(before[0]);
    // At the very end the totals stand where the rows end, which a row of a fraction of a
    // pixel may leave half a pixel up: so does a table drawn whole.
    const end = (await totals.boundingBox())?.y ?? NaN;
    expect(Math.abs(end - (before[1]?.y ?? NaN))).toBeLessThanOrEqual(0.5);
    // At the end, the last row is drawn, and it is the last of all.
    await expect(cardRows(page).last()).toHaveAttribute('aria-rowindex', String(ALL + 1));
  });

  test('a row stays where it is while the window moves under it', async ({ page }) => {
    await openLong(page);
    await scrollBy(page, 3000);
    const viewHeight = await table(page).evaluate((element) => element.clientHeight);
    const row = rowOf(page, await rowInSight(page));
    const y = await top(row);
    // Far enough for the window to move, not so far that the row leaves it.
    const step = Math.round(viewHeight * 0.6);
    await scrollBy(page, step);
    await expect.poll(() => top(row)).toBeCloseTo(y - step, 0);
    await scrollBy(page, -step);
    await expect.poll(() => top(row)).toBeCloseTo(y, 0);
  });

  test('the arrows go from row to row past the window', async ({ page }) => {
    await openLong(page);
    const first = await cardRows(page).first().getAttribute('data-card');
    await titleCell(page, first ?? '').focus();
    for (let at = 0; at < 120; at += 1) await page.keyboard.press('ArrowDown');
    const focused = page.locator(':focus');
    await expect(focused).toHaveAttribute('data-kind', 'title');
    await expect(focused.locator('xpath=..')).toHaveAttribute('aria-rowindex', '122');
    await expect(focused).toBeInViewport();
    expect(await scrollTop(page)).toBeGreaterThan(3000);
  });

  test('from the middle, the first and last rows and the arrows on from them come to rows not drawn', async ({
    page,
  }) => {
    await openLong(page);
    await scrollBy(page, 4500);
    await titleCell(page, await rowInSight(page)).focus();
    const focusedRow = page.locator('[data-nav-row]:has(:focus)');
    await expect(table(page).locator('[aria-rowindex="2"]')).toHaveCount(0);

    await page.keyboard.press('ControlOrMeta+Home');
    await expect(focusedRow).toHaveAttribute('data-row', 'header');
    await page.keyboard.press('ArrowDown');
    await expect(focusedRow).toHaveAttribute('aria-rowindex', '2');
    await expect(page.locator(':focus')).toBeInViewport();
    await page.keyboard.press('ArrowDown');
    await expect(focusedRow).toHaveAttribute('aria-rowindex', '3');
    expect(await scrollTop(page)).toBeLessThan(200);

    await page.keyboard.press('ControlOrMeta+End');
    await expect(focusedRow).toHaveAttribute('data-row', 'calculations');
    await page.keyboard.press('ArrowUp');
    await expect(focusedRow).toHaveAttribute('data-row', /^add:/);
    await page.keyboard.press('ArrowUp');
    await expect(focusedRow).toHaveAttribute('aria-rowindex', String(ALL + 1));
    await expect(page.locator(':focus')).toBeInViewport();
  });

  test('a title being typed keeps its text while the table is scrolled away and back', async ({
    page,
  }) => {
    await openLong(page);
    const first = (await cardRows(page).first().getAttribute('data-card')) ?? '';
    await titleCell(page, first).click();
    const field = rowOf(page, first).locator('input');
    await expect(field).toBeFocused();
    await field.fill('Half typed');
    await table(page).evaluate((element) => {
      element.scrollTop = element.scrollHeight;
    });
    await expect(cardRows(page).last()).toHaveAttribute('aria-rowindex', String(ALL + 1));
    await table(page).evaluate((element) => {
      element.scrollTop = 0;
    });
    await expect(field).toHaveValue('Half typed');
    await expect(field).toBeFocused();
  });

  test('a row dragged to the bottom edge is carried past the window, and lands at its gap', async ({
    page,
  }, testInfo) => {
    test.skip(testInfo.project.name !== 'desktop', 'dragging a row needs a mouse');
    const opened = await openLong(page);
    const dragged = (await cardRows(page).first().getAttribute('data-card')) ?? '';
    const none = { x: 0, y: 0, width: 0, height: 0 };
    const from = (await titleCell(page, dragged).boundingBox()) ?? none;
    const box = (await table(page).boundingBox()) ?? none;
    const x = from.x + from.width / 2;
    await page.mouse.move(x, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(x + 2, from.y + from.height / 2 + 8, { steps: 2 });
    // At the bottom edge: the table scrolls by itself, past rows that were not drawn.
    await page.mouse.move(x, box.y + box.height - 8, { steps: 10 });
    await expect.poll(() => scrollTop(page), { timeout: 15_000 }).toBeGreaterThan(2500);
    // Back in the middle, the table stops; the gap is where the pointer is.
    await page.mouse.move(x, box.y + box.height / 2, { steps: 4 });
    const marked = table(page).locator('[data-nav-row][data-drop-before]');
    await expect(marked).toHaveCount(1);
    const before = await marked.getAttribute('data-card');
    await page.mouse.up();
    await expect(table(page)).not.toHaveAttribute('data-dragging');

    await expect
      .poll(async () => {
        const order = await storedOrder(page, opened);
        return order[order.indexOf(dragged) + 1];
      })
      .toBe(before);
    expect((await storedOrder(page, opened)).indexOf(dragged)).toBeGreaterThan(50);
  });

  test('a range is selected across rows that are not drawn', async ({ page }) => {
    await openLong(page);
    const first = (await cardRows(page).first().getAttribute('data-card')) ?? '';
    // X on a cell takes its row in, on every layout.
    await titleCell(page, first).focus();
    await page.keyboard.press('x');
    await expect(page.getByTestId('selection-status')).toHaveText('1 selected');
    await table(page).evaluate((element) => {
      element.scrollTop = element.scrollHeight;
    });
    const last = cardRows(page).last();
    await expect(last).toHaveAttribute('aria-rowindex', String(ALL + 1));
    await last.locator('[data-kind="title"]').click({ modifiers: ['Shift'] });
    // As far as a selection goes: the 200 rows from the first, most of them never drawn.
    await expect(page.getByTestId('selection-status')).toHaveText('200 selected');
  });
});
