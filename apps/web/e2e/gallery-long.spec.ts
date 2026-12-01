/**
 * A gallery of 252 cards (the twelve of "Getting started with fvoci" and 240
 * more), which draws a window of the rows of its grid (gallery-window.ts):
 * those near what is in sight, the focus, the open menu and the card opened
 * last, and a blank across the grid for every run of the others. A card
 * stays in its column and where it is while the window moves, a screen
 * reader is told where each card stands among all of them, Tab goes from
 * card to card past the window, a menu stays open while its card is scrolled
 * out of sight, a card opened far from what is in sight is drawn, in sight,
 * once it is closed, and a range is selected across rows that are not drawn.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { boardPath } from './address.ts';

const MORE = 240;
const ALL = MORE + 12;

interface Dev {
  backend: {
    latency: number;
    workspaces(): Promise<{ id: string }[]>;
    boards(workspaceId: string): Promise<{ id: string; title: string }[]>;
    views(boardId: string): Promise<{ id: string; title: string }[]>;
    createCard(boardId: string, draft: { title: string }): Promise<{ id: string }>;
  };
}

const gallery = (page: Page): Locator => page.getByTestId('gallery');
const items = (page: Page): Locator =>
  page.getByTestId('gallery-grid').locator('li[aria-posinset]');
const itemOf = (page: Page, cardId: string): Locator =>
  page.getByTestId('gallery-grid').locator(`li:has(> [data-card="${cardId}"])`);
const scrollBy = (page: Page, by: number): Promise<void> =>
  gallery(page).evaluate((element, down) => {
    element.scrollTop += down;
  }, by);

/** Goes to an address the app's own way: a reload would make the seed anew. */
async function go(page: Page, address: string): Promise<void> {
  await page.evaluate((to) => {
    history.pushState(null, '', to);
    window.dispatchEvent(new PopStateEvent('popstate'));
  }, address);
}

/** Makes the 240 cards while another board is shown, then shows the gallery; their ids. */
async function openLong(page: Page): Promise<string[]> {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/');
  await expect(page.getByTestId('board-page')).toBeVisible();
  const found = await page.evaluate(async () => {
    const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
    const [workspace] = await backend.workspaces();
    const boards = await backend.boards(workspace?.id ?? '');
    const boardId = boards.find((board) => board.title === 'Getting started with fvoci')?.id ?? '';
    const views = await backend.views(boardId);
    return {
      boardId,
      viewId: views.find((view) => view.title === 'Gallery')?.id ?? '',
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
  const made = await page.evaluate(
    async ({ boardId, many }) => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      backend.latency = 0;
      const ids: string[] = [];
      for (let at = 0; at < many; at += 1) {
        const card = await backend.createCard(boardId, {
          title: `Tile ${String(at + 1).padStart(3, '0')}`,
        });
        ids.push(card.id);
      }
      return ids;
    },
    { boardId: found.boardId, many: MORE },
  );
  await go(page, boardPath(found.boardId, found.viewId));
  await expect(items(page).first()).toHaveAttribute('aria-setsize', String(ALL));
  expect(errors).toEqual([]);
  return made;
}

/** The card in the middle of what is in sight, once one is drawn there. */
async function cardInSight(page: Page): Promise<string> {
  let found: string | undefined;
  await expect
    .poll(async () => {
      found = await gallery(page).evaluate((element) => {
        const box = element.getBoundingClientRect();
        const y = box.top + box.height / 2;
        const cards = [...element.querySelectorAll<HTMLElement>('[data-card]')];
        return cards.find((card) => {
          const rect = card.getBoundingClientRect();
          return rect.top <= y + 20 && rect.bottom > y - 20;
        })?.dataset.card;
      });
      return found;
    })
    .toBeDefined();
  return found ?? '';
}

/** The places (from 1) of the cards drawn, and their left edges. */
const drawn = (page: Page): Promise<{ at: number; left: number }[]> =>
  items(page).evaluateAll((all) =>
    all.map((item) => ({
      at: Number(item.getAttribute('aria-posinset')),
      left: Math.round(item.getBoundingClientRect().left),
    })),
  );

test.describe('a gallery of more cards than it draws', () => {
  test('draws whole rows of them, each card in its column, and tells where each stands', async ({
    page,
  }) => {
    await openLong(page);
    const first = await drawn(page);
    expect(first.length).toBeLessThan(ALL / 2);
    expect(first[0]?.at).toBe(1);
    const lefts = [...new Set(first.map((card) => card.left))].sort((a, b) => a - b);
    const columns = lefts.length;

    for (const fraction of [0.4, 0.8]) {
      await gallery(page).evaluate((element, at) => {
        element.scrollTop = Math.round(element.scrollHeight * at);
      }, fraction);
      await expect(itemOf(page, await cardInSight(page))).toBeInViewport();
      const now = await drawn(page);
      // A run of cards drawn starts at the start of a row, in the first column.
      const starts = now.filter((card, index) => index === 0 || now[index - 1]?.at !== card.at - 1);
      for (const start of starts) {
        expect((start.at - 1) % columns, `card ${String(start.at)}`).toBe(0);
        expect(start.left).toBe(lefts[0]);
      }
      for (const card of now) expect(card.left).toBe(lefts[(card.at - 1) % columns]);
    }
    await gallery(page).evaluate((element) => {
      element.scrollTop = element.scrollHeight;
    });
    await expect(items(page).last()).toHaveAttribute('aria-posinset', String(ALL));
    await expect(page.getByTestId('gallery-new')).toBeInViewport();
  });

  test('a card stays where it is while the window moves under it', async ({ page }) => {
    await openLong(page);
    await scrollBy(page, 4000);
    const item = itemOf(page, await cardInSight(page));
    const y = (await item.boundingBox())?.y ?? NaN;
    const step = Math.round(
      (await gallery(page).evaluate((element) => element.clientHeight)) * 0.6,
    );
    await scrollBy(page, step);
    await expect.poll(async () => (await item.boundingBox())?.y).toBeCloseTo(y - step, 0);
    await scrollBy(page, -step);
    await expect.poll(async () => (await item.boundingBox())?.y).toBeCloseTo(y, 0);
  });

  test('Tab goes from card to card past the window', async ({ page }, testInfo) => {
    test.skip(testInfo.project.name !== 'desktop', 'Tab is a keyboard’s');
    await openLong(page);
    await page.getByTestId('gallery-grid').locator('[data-card]').first().focus();
    const place = (): Promise<number> =>
      page.evaluate(() =>
        Number(document.activeElement?.closest('li')?.getAttribute('aria-posinset') ?? 0),
      );
    for (let presses = 0; presses < 400 && (await place()) < 60; presses += 1) {
      await page.keyboard.press('Tab');
    }
    expect(await place()).toBeGreaterThanOrEqual(60);
    await expect(page.locator(':focus')).toBeInViewport();
  });

  test('a menu stays open while its card is out of sight', async ({ page }) => {
    await openLong(page);
    const cardId = (await page.locator('[data-card]').first().getAttribute('data-card')) ?? '';
    await itemOf(page, cardId).locator(`[data-card-menu="${cardId}"]`).click();
    const menu = page.getByRole('menu');
    await expect(menu).toBeVisible();
    await scrollBy(page, 6000);
    await page.waitForTimeout(200);
    await expect(itemOf(page, cardId)).toBeAttached();
    await expect(menu).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(menu).toBeHidden();
  });

  test('a card opened by its address is drawn, with the focus, in sight once it is closed', async ({
    page,
  }) => {
    const made = await openLong(page);
    const cardId = made[200] ?? '';
    await expect(itemOf(page, cardId)).toHaveCount(0);
    await page.evaluate((id) => {
      history.pushState(null, '', `${location.pathname}/${encodeURIComponent(id)}`);
      window.dispatchEvent(new PopStateEvent('popstate'));
    }, cardId);
    await expect(page.getByTestId('card-dialog')).toContainText('Tile 201');
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('card-dialog')).toBeHidden();
    await expect(page.locator(`[data-card="${cardId}"]`)).toBeFocused();
    await expect(itemOf(page, cardId)).toBeInViewport();
  });

  test('a range is selected across rows that are not drawn', async ({ page }) => {
    await openLong(page);
    const first = page.getByTestId('gallery-grid').locator('[data-card]').first();
    await first.click({ modifiers: ['ControlOrMeta'] });
    await expect(page.getByTestId('selection-status')).toHaveText('1 selected');
    await gallery(page).evaluate((element) => {
      element.scrollTop = element.scrollHeight;
    });
    const last = items(page).last();
    await expect(last).toHaveAttribute('aria-posinset', String(ALL));
    await last.locator('[data-card]').click({ modifiers: ['Shift'] });
    // As far as a selection goes: the 200 cards from the first, most of them never drawn.
    await expect(page.getByTestId('selection-status')).toHaveText('200 selected');
  });
});
