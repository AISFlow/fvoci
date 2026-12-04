/**
 * The search of the workspace, on the backend in memory: its keys and its two
 * buttons (the top bar's, the sidebar's, from a phone's drawer too), the
 * places to go to at once and what the search of bodies found as one list,
 * finding by a word of a body and going there by the keyboard alone, the
 * boards of another workspace, going to a page of a wiki, the kinds, an
 * earlier answer that comes late, what the dialog says of each state of the
 * search, and a client configuration that says bodies are not searched
 * (`?search=0`), where the search goes to places by their titles alone.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { ON_A_CARD, ON_A_VIEW, placeOf } from './address.ts';
import { primaryKey, primaryName } from './keyboard.support.ts';
import { newWiki, pageTree, showTree, wikiPath, wikiScreen } from './wiki.support.ts';
import {
  boardMenu,
  chooseFromMenu,
  nextFrame,
  openApp,
  shell,
  showSidebar,
  sidebar,
  stageOf,
  strip,
  topBar,
  undoInBar,
} from './shell.support.ts';

/** What the page's development handle offers this test (src/app/backend.ts). Only what is used. */
interface Dev {
  backend: {
    latency: number;
    workspaces(): Promise<{ id: string; kind?: string }[]>;
    boards(workspaceId: string): Promise<{ id: string; title: string }[]>;
    createCard(boardId: string, draft: object): Promise<{ id: string }>;
    createBoard(
      workspaceId: string,
      draft: object,
      view: object,
    ): Promise<{ board: { id: string } }>;
    card(boardId: string, cardId: string): Promise<unknown>;
    failNext(method: string, error: unknown): void;
    search: { find(workspaceId: string, ask: object): Promise<unknown[]> };
    wiki: { createPage(wikiId: string, draft: object): Promise<{ id: string }> };
  };
}

const dialog = (page: Page): Locator => page.getByTestId('search-dialog');
const field = (page: Page): Locator => page.getByTestId('search-field');
const hits = (page: Page): Locator => dialog(page).locator('[data-search-hit]');
const options = (page: Page): Locator => dialog(page).getByRole('option');
const chosen = (page: Page): Locator =>
  dialog(page).locator('[role="option"][aria-selected="true"]');
/** The titles of the places of a section (`jumps`, `more`) offered to go to at once. */
const placeTitles = (page: Page, section: string): Locator =>
  dialog(page).getByTestId(`search-${section}`).locator('[data-place-title]');

const paragraph = (text: string): object => ({
  type: 'doc',
  content: [{ type: 'paragraph', content: [{ type: 'text', text }] }],
});

/** Makes a card on a board of the seed (the first, unless named), with a title and a body. */
async function cardWith(
  page: Page,
  title: string,
  body: string,
  boardTitle = 'Project schedule',
): Promise<string> {
  return page.evaluate(
    async ({ title, body, boardTitle }) => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      const [workspace] = await backend.workspaces();
      const boards = await backend.boards(workspace?.id ?? '');
      const board = boards.find((each) => each.title.startsWith(boardTitle));
      if (!board) throw new Error(`no board ${boardTitle}`);
      return (await backend.createCard(board.id, { title, body })).id;
    },
    { title, body: paragraph(body), boardTitle },
  );
}

/** Makes pages at the top of a wiki, one after another, with these titles. */
async function pagesIn(page: Page, wikiId: string, titles: string[]): Promise<string[]> {
  return page.evaluate(
    async ({ wikiId, titles }) => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      const made: string[] = [];
      for (const title of titles) made.push((await backend.wiki.createPage(wikiId, { title })).id);
      return made;
    },
    { wikiId, titles },
  );
}

/** Opens the search by its keys, finds the one card the words find, and goes to it. */
async function goTo(page: Page, words: string, title: string): Promise<void> {
  await page.keyboard.press(await primaryKey(page, 'k'));
  await search(page, words);
  await expect(dialog(page)).toHaveAttribute('data-status', 'found');
  await expect(hits(page).locator('[data-hit-title]')).toHaveText([title]);
  await page.keyboard.press('Enter');
  await expect(dialog(page)).toHaveCount(0);
  await expect(page.getByTestId('card-dialog')).toContainText(title);
}

/** Makes the next search refused with this status (and `Retry-After`, for 429). */
async function refuseNext(page: Page, status: number, extra: object = {}): Promise<void> {
  await page.evaluate(
    async ({ status, extra }) => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      const refusal = await backend.card('nowhere', 'nothing').catch((error: unknown) => error);
      const BackendError = (
        refusal as { constructor: new (status: number, body: object) => unknown }
      ).constructor;
      backend.failNext('search', new BackendError(status, { detail: 'refused', ...extra }));
    },
    { status, extra },
  );
}

/** Opens the app, once its search is known to be there (the button shows it). */
async function openWithSearch(page: Page): Promise<void> {
  await openApp(page);
  await expect(topBar(page).getByTestId('open-search')).toBeVisible();
}

async function search(page: Page, words: string): Promise<void> {
  await field(page).fill(words);
}

test.describe('the search of cards and pages', () => {
  test('the platform’s ⌘K or Ctrl+K opens it, Escape closes it and the focus goes back', async ({
    page,
  }) => {
    await openWithSearch(page);
    const open = topBar(page).getByTestId('open-search');
    await expect(open).toBeVisible();
    const modifier = await primaryName(page);
    await expect(open).toHaveAttribute('aria-keyshortcuts', `${modifier}+K`);
    // The other platform's modifier is no alias: on a Mac, Ctrl+K in a field deletes to the
    // end of the line. Pressed first, it leaves the search shut.
    await page.getByTestId('board-page').focus();
    await page.keyboard.press(`${modifier === 'Meta' ? 'Control' : 'Meta'}+k`);
    // A search the keys open is drawn by the next frame.
    await nextFrame(page);
    await expect(dialog(page)).toHaveCount(0);
    await page.keyboard.press(await primaryKey(page, 'k'));
    await expect(dialog(page)).toBeVisible();
    await expect(field(page)).toBeFocused();
    await expect(page.getByTestId('search-hint')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(dialog(page)).toHaveCount(0);
    await expect(page.getByTestId('board-page')).toBeFocused();
    // The button opens it too, and has the focus back.
    await open.click();
    await expect(field(page)).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(open).toBeFocused();
  });

  test('offers the boards to go to at once, then those whose title holds what is typed, in one list with what was found', async ({
    page,
  }) => {
    await openWithSearch(page);
    await cardWith(page, 'Calendar sync', 'the calendar of the quarter');
    const open = topBar(page).getByTestId('open-search');
    await open.click();
    const jumps = placeTitles(page, 'jumps');
    await expect(jumps.first()).toBeVisible();
    // Before anything is typed the first place is chosen, and the field says so.
    await expect(options(page).first()).toHaveAttribute('aria-selected', 'true');
    await expect(field(page)).toHaveAttribute('aria-expanded', 'true');
    await search(page, 'CALENDAR');
    await expect(jumps).toHaveText(['Content calendar']);
    await expect(hits(page).first()).toBeVisible();
    // One list: the board first and chosen, then what the search of bodies found.
    await expect(options(page).first().locator('[data-place-title]')).toHaveText(
      'Content calendar',
    );
    await expect(chosen(page).locator('[data-place-title]')).toHaveText('Content calendar');
    await expect(field(page)).toHaveAttribute(
      'aria-activedescendant',
      (await options(page).first().getAttribute('id')) ?? '',
    );
    await expect(dialog(page).getByRole('group', { name: 'Jump to' })).toBeVisible();
    await expect(dialog(page).getByRole('group', { name: 'Content & cards' })).toBeVisible();
    // The arrows go from the board into the hits, and back around.
    await page.keyboard.press('ArrowDown');
    await expect(chosen(page)).toHaveAttribute('data-search-hit', /.+/);
    const card = (await chosen(page).locator('[data-hit-title]').textContent()) ?? '';
    await page.keyboard.press('ArrowUp');
    await expect(chosen(page).locator('[data-place-title]')).toHaveText('Content calendar');
    await page.keyboard.press('ArrowUp');
    await expect(options(page).last()).toHaveAttribute('aria-selected', 'true');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Enter');
    await expect(dialog(page)).toHaveCount(0);
    await expect(page.getByTestId('card-dialog')).toContainText(card);

    // Enter on the board goes to it.
    await page.keyboard.press('Escape');
    await open.click();
    await search(page, 'study');
    await expect(jumps).toHaveText(['Study notes']);
    await page.keyboard.press('Enter');
    await expect(dialog(page)).toHaveCount(0);
    await expect(page).toHaveURL(ON_A_VIEW);
    await expect(topBar(page)).toContainText('Study notes');
    // Gone elsewhere: the focus is the new page's, not back on the button that opened the search.
    await expect(page.locator('main')).toBeFocused();
    await expect(open).not.toBeFocused();
  });

  test('the sidebar’s button, the top bar’s and the keys open the one search', async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await openWithSearch(page);
    const fromSidebar = sidebar(page).getByTestId('sidebar-open-search');
    await expect(fromSidebar).toHaveAttribute('aria-keyshortcuts', `${await primaryName(page)}+K`);
    await expect(fromSidebar.locator('kbd')).toHaveText(/K$/);
    const openers: [string, () => Promise<void>][] = [
      ['sidebar', () => fromSidebar.click()],
      ['top bar', () => topBar(page).getByTestId('open-search').click()],
      ['keys', async () => page.keyboard.press(await primaryKey(page, 'k'))],
    ];
    for (const [name, opening] of openers) {
      await opening();
      await expect(dialog(page), name).toBeVisible();
      await expect(dialog(page), name).toHaveCount(1);
      await expect(field(page), name).toBeFocused();
      await search(page, 'notes');
      await expect(placeTitles(page, 'jumps')).toHaveText(['Meeting notes', 'Study notes']);
      await page.keyboard.press('Escape');
      await expect(dialog(page), name).toHaveCount(0);
    }
    // The sidebar's button has the focus back, as the top bar's does.
    await fromSidebar.click();
    await page.keyboard.press('Escape');
    await expect(fromSidebar).toBeFocused();
  });

  test('a board of another workspace is offered by its title, named by its workspace, and gone to', async ({
    page,
  }) => {
    await openWithSearch(page);
    const boardId = await page.evaluate(async () => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      const own = (await backend.workspaces()).find((one) => one.kind === 'personal');
      if (!own) throw new Error('no own space');
      const made = await backend.createBoard(
        own.id,
        { title: 'Lagoon ledger', cardProperties: [] },
        { title: 'Board', fields: { viewType: 'board' } },
      );
      return made.board.id;
    });
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'lagoon');
    const more = dialog(page).getByTestId('search-more').locator('[data-search-place]');
    await expect(more).toHaveCount(1);
    await expect(more).toContainText('Lagoon ledger');
    await expect(more.locator('[data-place-note]')).toHaveText('My space');
    await expect(chosen(page)).toContainText('Lagoon ledger');
    await page.keyboard.press('Enter');
    await expect(dialog(page)).toHaveCount(0);
    await expect.poll(() => placeOf(page.url()).boardId).toBe(boardId);
    await expect(topBar(page).getByTestId('board-title')).toHaveValue('Lagoon ledger');
  });

  test('390 pixels wide, the drawer’s button closes the drawer, then opens the search, and Back leaves the page as it was', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openWithSearch(page);
    const address = page.url();
    const mark = (): Promise<unknown> =>
      page.evaluate(() => (history.state as Record<string, unknown> | null)?.fvociOverlay);
    for (const leaving of ['Back', 'Escape', 'close'] as const) {
      await showSidebar(page);
      // When the drawer's entry of the history went, and when the field had the focus: as the
      // events were made, for the search opens within the app's own `popstate` listener.
      await page.evaluate(() => {
        const times: { popped?: number; focused?: number } = {};
        Object.assign(window, { handoff: times });
        addEventListener('popstate', (event) => (times.popped ??= event.timeStamp), {
          once: true,
        });
        document.addEventListener('focusin', (event) => {
          if (
            event.target instanceof HTMLElement &&
            event.target.dataset.testid === 'search-field'
          ) {
            times.focused ??= event.timeStamp;
          }
        });
      });
      await sidebar(page).getByTestId('sidebar-open-search').click();
      await expect(dialog(page)).toBeVisible();
      await expect(dialog(page)).toHaveAttribute('data-compact', 'true');
      await expect(field(page)).toBeFocused();
      // Opened on the drawer's going back, not on the two seconds `afterOwnSteps` waits at most.
      const { popped, focused } = await page.evaluate(
        () => (window as unknown as { handoff: { popped?: number; focused?: number } }).handoff,
      );
      expect(popped, leaving).toBeDefined();
      // The field takes the focus after the drawer's entry went, not before it.
      expect((focused ?? Infinity) - (popped ?? 0), leaving).toBeGreaterThanOrEqual(0);
      expect((focused ?? Infinity) - (popped ?? 0), leaving).toBeLessThan(1000);
      await expect(shell(page)).toHaveAttribute('data-sidebar', 'closed');
      // One entry of the history, the search's: the drawer's went first.
      await expect.poll(mark).toBe(1);
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
      ).toBeLessThanOrEqual(0);
      if (leaving === 'Back') await page.goBack();
      else if (leaving === 'Escape') await page.keyboard.press('Escape');
      else await dialog(page).getByRole('button', { name: 'Close' }).click();
      await expect(dialog(page), leaving).toHaveCount(0);
      await expect(shell(page), leaving).toHaveAttribute('data-sidebar', 'closed');
      await expect.poll(mark, leaving).toBeUndefined();
      expect(page.url(), leaving).toBe(address);
      // The focus is back on what opened the drawer.
      await expect(topBar(page).getByTestId('open-sidebar'), leaving).toBeFocused();
    }
  });

  test('finds a card by a word of its body and opens it, by the keyboard alone', async ({
    page,
  }) => {
    await openWithSearch(page);
    const cardId = await cardWith(page, 'Quarterly review', 'The zephyrquokka migration is due');
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'zephyrquokka');
    await expect(dialog(page)).toHaveAttribute('data-status', 'found');
    await expect(hits(page)).toHaveCount(1);
    const hit = hits(page).first();
    await expect(hit).toHaveAttribute('aria-selected', 'true');
    await expect(hit.locator('[data-hit-title]')).toHaveText('Quarterly review');
    await expect(hit.locator('[data-hit-container]')).toHaveText(/Project schedule/);
    await expect(hit.locator('mark')).toHaveText('zephyrquokka');
    await expect(field(page)).toHaveAttribute(
      'aria-activedescendant',
      (await hit.getAttribute('id')) ?? '',
    );
    await expect(page.getByTestId('search-said')).toHaveText('Found: 1');
    await page.keyboard.press('Enter');
    await expect(dialog(page)).toHaveCount(0);
    await expect(page.getByTestId('card-dialog')).toBeVisible();
    await expect(page).toHaveURL(ON_A_CARD);
    expect(page.url()).toContain(cardId);
  });

  test('the arrows choose among what was found, around the ends', async ({ page }) => {
    await openWithSearch(page);
    await cardWith(page, 'First cassowary', 'one');
    await cardWith(page, 'Second cassowary', 'two');
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'cassowary');
    await expect(hits(page)).toHaveCount(2);
    const selected = dialog(page).locator('[role="option"][aria-selected="true"]');
    const first = await selected.textContent();
    await page.keyboard.press('ArrowDown');
    await expect(selected).not.toHaveText(first ?? '');
    await page.keyboard.press('ArrowDown');
    await expect(selected).toHaveText(first ?? '');
    await page.keyboard.press('ArrowUp');
    await expect(selected).not.toHaveText(first ?? '');
  });

  test('finds one kind at a time', async ({ page }) => {
    await openWithSearch(page);
    await cardWith(page, 'Platypus plan', 'a body');
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'platypus');
    await expect(hits(page)).toHaveCount(1);
    // Diaries are the own space's: their entries are no kind to find here.
    await expect(dialog(page).getByRole('radio', { name: 'Diary' })).toHaveCount(0);
    await dialog(page).getByRole('radio', { name: 'Pages' }).click();
    await expect(dialog(page)).toHaveAttribute('data-status', 'none');
    await expect(page.getByTestId('search-said')).toHaveText('Nothing found.');
    await dialog(page).getByRole('radio', { name: 'Cards' }).click();
    await expect(hits(page)).toHaveCount(1);
    await expect(hits(page).first()).toHaveAttribute('data-kind', 'card');
  });

  test('an earlier answer that comes late does not take the place of the last one', async ({
    page,
  }) => {
    await openWithSearch(page);
    await cardWith(page, 'Ocelot one', 'first');
    await cardWith(page, 'Ocelot two', 'second');
    // Each search waits until the test lets it answer, in the order the test chooses.
    await page.evaluate(() => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      const held: (() => Promise<void>)[] = [];
      const find = backend.search.find.bind(backend.search);
      backend.search.find = (workspaceId, ask) =>
        new Promise((resolve, reject) => {
          held.push(() => find(workspaceId, ask).then(resolve, reject));
        });
      Object.assign(window, { heldSearches: held });
    });
    const held = (): Promise<number> =>
      page.evaluate(() => (window as unknown as { heldSearches: unknown[] }).heldSearches.length);
    const answer = (index: number): Promise<void> =>
      page.evaluate(async (at) => {
        await (window as unknown as { heldSearches: (() => Promise<void>)[] }).heldSearches[at]?.();
      }, index);
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'ocelot');
    await expect.poll(held).toBe(1);
    await search(page, 'ocelot two');
    await expect.poll(held).toBe(2);
    await answer(1);
    await expect(hits(page)).toHaveCount(1);
    await expect(hits(page).locator('[data-hit-title]')).toHaveText('Ocelot two');
    // The first answer arrives, and is dropped.
    await answer(0);
    await expect(hits(page)).toHaveCount(1);
    await expect(hits(page).locator('[data-hit-title]')).toHaveText('Ocelot two');
  });

  test('a card gone to from another card takes its place: closing it shows the board', async ({
    page,
  }) => {
    await openWithSearch(page);
    await cardWith(page, 'Heron first', 'egret one');
    await cardWith(page, 'Heron second', 'egret two');
    await goTo(page, 'egret one', 'Heron first');
    await goTo(page, 'egret two', 'Heron second');
    // The card shown in place of the other has the focus: Escape reaches it.
    await expect(page.getByTestId('card-dialog')).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('card-dialog')).toHaveCount(0);
    await expect(page).toHaveURL(ON_A_VIEW);
    // The page before the first card is still a step back: no card is left in between.
    await page.goBack();
    await expect(page.getByTestId('card-dialog')).toHaveCount(0);
  });

  test('a card of another board opens over that board, and closing it leaves the board', async ({
    page,
  }) => {
    await openWithSearch(page);
    await cardWith(page, 'Lemur here', 'tamarin near');
    const there = await cardWith(page, 'Lemur there', 'tamarin far', 'Issue tracker');
    await goTo(page, 'tamarin near', 'Lemur here');
    const before = placeOf(page.url());
    await goTo(page, 'tamarin far', 'Lemur there');
    await expect(page).toHaveURL(ON_A_CARD);
    const shown = placeOf(page.url());
    expect(shown.cardId).toBe(there);
    expect(shown.boardId).not.toBe(before.boardId);
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('card-dialog')).toHaveCount(0);
    await expect(page).toHaveURL(ON_A_VIEW);
    expect(placeOf(page.url()).boardId).toBe(shown.boardId);
  });

  test('a page opens over its wiki, another of it in its place, a card from it and back, and Back goes where each was', async ({
    page,
  }) => {
    await openWithSearch(page);
    const board = placeOf(page.url()).boardId;
    const wikiId = await newWiki(page, 'Handbook');
    // Not the wiki's first page: going over the wiki would show that one by itself.
    const [keeping, harbour] = await pagesIn(page, wikiId, ['Lighthouse keeping', 'Harbour log']);
    const card = await cardWith(page, 'Keeper notes', 'the beacon is lit');
    await page.goBack();
    await expect(page).toHaveURL(ON_A_VIEW);
    const title = wikiScreen(page).getByTestId('page-title');
    const onPage = (pageId = ''): RegExp => new RegExp(`${wikiPath(wikiId, pageId)}$`);

    // From a board, over the wiki.
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'harbour');
    await expect(dialog(page)).toHaveAttribute('data-status', 'found');
    await expect(hits(page)).toHaveCount(1);
    await expect(hits(page).first()).toHaveAttribute('data-kind', 'page');
    await expect(hits(page).first().locator('[data-hit-container]')).toHaveText('Handbook');
    await page.keyboard.press('Enter');
    await expect(dialog(page)).toHaveCount(0);
    await expect(page).toHaveURL(onPage(harbour));
    await expect(title).toHaveValue('Harbour log');
    // Not left on nothing: Tab goes on from the page.
    await expect(page.locator('main')).toBeFocused();

    // Another page of the wiki shown, as from its tree.
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'lighthouse');
    await expect(hits(page).locator('[data-hit-title]')).toHaveText(['Lighthouse keeping']);
    await page.keyboard.press('Enter');
    await expect(page).toHaveURL(onPage(keeping));
    await expect(title).toHaveValue('Lighthouse keeping');
    await expect(page.locator('main')).toBeFocused();

    // A card from a page, and a page from the card.
    await goTo(page, 'beacon', 'Keeper notes');
    expect(placeOf(page.url())).toMatchObject({ boardId: board, cardId: card });
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'harbour');
    await expect(hits(page).locator('[data-hit-title]')).toHaveText(['Harbour log']);
    await page.keyboard.press('Enter');
    await expect(page).toHaveURL(onPage(harbour));
    await expect(title).toHaveValue('Harbour log');

    // Back, one place at a time.
    await page.goBack();
    await expect(page).toHaveURL(ON_A_CARD);
    await expect(page.getByTestId('card-dialog')).toContainText('Keeper notes');
    await page.goBack();
    await expect(page).toHaveURL(onPage(keeping));
    await expect(title).toHaveValue('Lighthouse keeping');
    await page.goBack();
    await expect(page).toHaveURL(onPage(harbour));
    await expect(title).toHaveValue('Harbour log');
    await page.goBack();
    await expect(page).toHaveURL(ON_A_VIEW);
    expect(placeOf(page.url()).boardId).toBe(board);
  });

  test('390 pixels wide, the search opens nothing over the drawer of the pages', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openWithSearch(page);
    const wikiId = await newWiki(page, 'Handbook');
    const [pier] = await pagesIn(page, wikiId, ['Pier']);
    await topBar(page).getByTestId('open-search').click();
    await search(page, 'pier');
    await expect(hits(page).locator('[data-hit-title]')).toHaveText(['Pier']);
    await page.keyboard.press('Enter');
    await expect(page).toHaveURL(new RegExp(`${wikiPath(wikiId, pier)}$`));
    await showTree(page);
    // The drawer keeps the top bar away, its button with it, and the keys open no search.
    await expect(topBar(page)).toHaveAttribute('inert', '');
    await page.keyboard.press(await primaryKey(page, 'k'));
    await expect(dialog(page)).toHaveCount(0);
    await expect(pageTree(page)).toBeVisible();
    await page.goBack();
    await expect(pageTree(page)).toBeHidden();
    await expect(page).toHaveURL(new RegExp(`${wikiPath(wikiId, pier)}$`));
  });

  test('the keys open nothing over a drawer or another dialog', async ({ page }) => {
    await openWithSearch(page);
    if (await strip(page).isVisible()) {
      await strip(page).getByTestId('strip-open-settings').click();
    } else {
      await showSidebar(page);
      await sidebar(page).getByTestId('open-settings').click();
    }
    await expect(page.getByTestId('settings-dialog')).toBeVisible();
    await page.keyboard.press(await primaryKey(page, 'k'));
    await expect(dialog(page)).toHaveCount(0);
    await expect(page.getByTestId('settings-dialog')).toBeVisible();
  });

  test('Enter while newer words are searched for goes to what they find, not to the older list', async ({
    page,
  }) => {
    await openWithSearch(page);
    await cardWith(page, 'Gecko older', 'iguana');
    await cardWith(page, 'Gecko newer', 'iguana basilisk');
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'iguana');
    await expect(hits(page)).toHaveCount(2);
    // The next search answers when the test lets it.
    await page.evaluate(() => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      const find = backend.search.find.bind(backend.search);
      backend.search.find = (workspaceId, ask) =>
        new Promise((resolve, reject) => {
          Object.assign(window, {
            letSearchAnswer: () => find(workspaceId, ask).then(resolve, reject),
          });
        });
    });
    await search(page, 'iguana basilisk');
    await expect(dialog(page)).toHaveAttribute('data-status', 'searching');
    await expect.poll(() => page.evaluate(() => 'letSearchAnswer' in window)).toBe(true);
    await page.keyboard.press('Enter');
    await expect(dialog(page)).toBeVisible();
    await expect(page.getByTestId('card-dialog')).toHaveCount(0);
    await page.evaluate(async () => {
      await (window as unknown as { letSearchAnswer: () => Promise<void> }).letSearchAnswer();
    });
    await expect(dialog(page)).toHaveCount(0);
    await expect(page.getByTestId('card-dialog')).toContainText('Gecko newer');
  });

  test('the keys open nothing over a confirmation', async ({ page }) => {
    await openWithSearch(page);
    test.skip((await stageOf(page)) !== 'expanded', 'a sidebar beside the board, no drawer');
    await chooseFromMenu(page, boardMenu(page, 'Meeting notes'), 'delete');
    await expect(page.getByTestId('confirm-dialog')).toBeVisible();
    await page.keyboard.press(await primaryKey(page, 'k'));
    await expect(dialog(page)).toHaveCount(0);
    await expect(page.getByTestId('confirm-dialog')).toBeVisible();
  });

  test('what a body says is shown as text, the matched words marked', async ({ page }) => {
    await openWithSearch(page);
    await cardWith(page, 'Markup', 'before <script>alert(1)</script> wombat <b>after</b>');
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'wombat');
    const snippet = hits(page).first().locator('[data-hit-snippet]');
    await expect(snippet).toHaveText('before <script>alert(1)</script> wombat <b>after</b>');
    await expect(snippet.locator('script, b')).toHaveCount(0);
    await expect(snippet.locator('mark')).toHaveText('wombat');
  });

  test('each state of the search says what it is', async ({ page }) => {
    await openWithSearch(page);
    await cardWith(page, 'Narwhal notes', 'body');
    await page.keyboard.press(await primaryKey(page, 'k'));
    // Not available: said, with a way to try again.
    await refuseNext(page, 503, { reason: 'search_unavailable' });
    await search(page, 'narwhal');
    await expect(dialog(page)).toHaveAttribute('data-status', 'unavailable');
    await expect(dialog(page)).toContainText('Search is not available right now.');
    await page.getByTestId('search-retry').click();
    await expect(hits(page)).toHaveCount(1);
    // Too many: said, and asked again by itself after the time given.
    await refuseNext(page, 429, { retryAfter: 1 });
    await search(page, 'narwhal notes');
    await expect(dialog(page)).toHaveAttribute('data-status', 'limited');
    await expect(dialog(page)).toContainText('Searching again in a moment');
    await expect(dialog(page)).toHaveAttribute('data-status', 'found');
    // Nothing: said.
    await search(page, 'nothing-has-this-word');
    await expect(dialog(page)).toHaveAttribute('data-status', 'none');
    // The field takes no more than the server does.
    await expect(field(page)).toHaveAttribute('maxlength', '200');
  });

  test('where bodies are not searched, the search goes to places by their titles alone', async ({
    page,
  }) => {
    await openApp(page, '/?search=0');
    await expect(undoInBar(page)).toBeVisible();
    await cardWith(page, 'Tapir plan', 'a tapir of a body');
    await topBar(page).getByTestId('open-search').click();
    await expect(field(page)).toBeFocused();
    await expect(dialog(page).getByTestId('search-kinds')).toHaveCount(0);
    await expect(page.getByTestId('search-hint')).toHaveText(
      'Type a title to go to a board, wiki, course, trip or diary.',
    );
    // A card is not found by its words; nothing is said to be searched for.
    await search(page, 'tapir');
    await expect(dialog(page)).toHaveAttribute('data-status', 'none');
    // Said once the boards of every workspace have answered: not while they are asked for.
    await expect(dialog(page).locator('[role="listbox"]')).toHaveAttribute('aria-busy', 'false');
    await expect(page.getByTestId('search-said')).toHaveText('Nothing found.');
    await expect(dialog(page)).toContainText('Nothing found.');
    await expect(hits(page)).toHaveCount(0);
    await search(page, 'issue');
    await expect(placeTitles(page, 'jumps')).toHaveText(['Issue tracker']);
    await expect(page.getByTestId('search-said')).toHaveText('Found: 1');
    await page.keyboard.press('Escape');
    // The keys open it too, and so does the sidebar's button.
    await page.keyboard.press(await primaryKey(page, 'k'));
    await expect(dialog(page)).toBeVisible();
    await page.keyboard.press('Enter');
    await expect(dialog(page)).toHaveCount(0);
  });

  test('390 pixels wide, the button is there and the dialog fills the screen', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openWithSearch(page);
    // The button takes its room from the members' word, not from the title, and fits.
    await expect(topBar(page).getByTestId('board-members-count')).toHaveText(/^\d+$/, {
      useInnerText: true,
    });
    const title = await topBar(page).getByRole('heading', { level: 1 }).boundingBox();
    expect(title?.width).toBeGreaterThan(0);
    const rights = await topBar(page)
      .getByRole('button')
      .evaluateAll((buttons) => buttons.map((button) => button.getBoundingClientRect().right));
    expect(rights.length).toBeGreaterThan(4);
    expect(Math.max(...rights)).toBeLessThanOrEqual(390);
    await cardWith(page, 'Axolotl', 'small screens');
    await topBar(page).getByTestId('open-search').click();
    await expect(dialog(page)).toHaveAttribute('data-compact', 'true');
    // Once it has opened: it zooms in from a little smaller.
    await expect.poll(async () => (await dialog(page).boundingBox())?.width).toBe(390);
    expect((await dialog(page).boundingBox())?.x).toBe(0);
    await search(page, 'axolotl');
    await hits(page).first().click();
    await expect(page.getByTestId('card-dialog')).toBeVisible();
    await expect(dialog(page)).toHaveCount(0);
  });

  test('a phone held sideways, too low for the dialog, is filled by it from edge to edge', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 844, height: 390 });
    await openWithSearch(page);
    await page.keyboard.press(await primaryKey(page, 'k'));
    await expect(dialog(page)).toHaveAttribute('data-compact', 'true');
    await expect.poll(async () => (await dialog(page).boundingBox())?.width).toBe(844);
    expect((await dialog(page).boundingBox())?.x).toBe(0);
  });

  test('a hit opened in a new tab leaves the search open, the focus in its field', async ({
    page,
  }) => {
    await openWithSearch(page);
    await cardWith(page, 'Ibis', 'a tab of its own');
    await page.keyboard.press(await primaryKey(page, 'k'));
    await search(page, 'ibis');
    await expect(hits(page)).toHaveCount(1);
    // The browser's click: a new tab (in the background, of no interest here), the search left open.
    await hits(page)
      .first()
      .click({ modifiers: ['ControlOrMeta'] });
    await expect(dialog(page)).toBeVisible();
    await expect(field(page)).toBeFocused();
    await expect(hits(page).first()).toHaveAttribute('aria-selected', 'true');
    await page.keyboard.press('Enter');
    await expect(page.getByTestId('card-dialog')).toBeVisible();
  });
});
