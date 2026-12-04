/**
 * What the tests of the shell share: where its parts are on the page, and
 * bringing the list of boards into view whatever the stage.
 *
 * The three projects are the three stages (`desktop` expanded, `middle`
 * medium, `mobile` compact). A test asks the page which stage it is in
 * rather than the project for its name, so it also holds when it sets a
 * size of its own.
 */
import { expect, type CDPSession, type Locator, type Page } from '@playwright/test';

import { SETTLED } from './address.ts';
import { touchScreen } from './touch.support.ts';

export type Stage = 'compact' | 'medium' | 'expanded';

export const shell = (page: Page): Locator => page.getByTestId('app-shell');
/** The list of boards: a column beside the board, or the drawer. */
export const sidebar = (page: Page): Locator => page.getByTestId('sidebar');
export const strip = (page: Page): Locator => page.getByTestId('sidebar-strip');
export const topBar = (page: Page): Locator => page.getByTestId('top-bar');
export const pane = (page: Page): Locator => page.locator('main');
export const scrim = (page: Page): Locator => page.getByTestId('sidebar-scrim');

/** The first board of the seed, which the root address shows. */
export const FIRST_BOARD = 'Project schedule';
/** The board of the seed the reader can only read. */
export const READ_ONLY_BOARD = 'Study notes';

/** Opens the app and waits for the board; fails on anything the page throws while it loads. */
export async function openApp(page: Page, address = '/'): Promise<void> {
  const errors: string[] = [];
  const onPageError = (error: Error): void => {
    errors.push(error.message);
  };
  page.on('pageerror', onPageError);
  try {
    await page.goto(address);
    await expect(page.getByTestId('board-page')).toBeVisible();
    // The address has settled on the first view of the board, and lazy chunks have finished arriving.
    await expect(page).toHaveURL(SETTLED);
    await page.waitForLoadState('networkidle');
  } finally {
    page.off('pageerror', onPageError);
  }
  expect(errors).toEqual([]);
}

export async function stageOf(page: Page): Promise<Stage> {
  return (await shell(page).getAttribute('data-stage')) as Stage;
}

/** How the list of boards stands: `fixed` beside the board, out as a `drawer`, or `closed`. */
export async function sidebarState(page: Page): Promise<string | null> {
  return shell(page).getAttribute('data-sidebar');
}

/** Brings the list of boards into view: nothing to do where it is fixed, the drawer elsewhere. */
export async function showSidebar(page: Page): Promise<void> {
  const state = await sidebarState(page);
  if (state === 'closed') {
    const stage = await stageOf(page);
    await page.getByTestId(stage === 'compact' ? 'open-sidebar' : 'expand-sidebar').click();
  }
  await expect(shell(page)).not.toHaveAttribute('data-sidebar', 'closed');
  await expect(sidebar(page).getByTestId('close-sidebar')).toBeVisible();
  // A drawer slides in: what is in it is where it will be once it has arrived.
  await expect.poll(async () => (await sidebar(page).boundingBox())?.x).toBe(0);
}

/** Closes the drawer, if the list is one. */
export async function hideSidebar(page: Page): Promise<void> {
  if ((await sidebarState(page)) !== 'drawer') return;
  await sidebar(page).getByTestId('close-sidebar').click();
  await expect(shell(page)).toHaveAttribute('data-sidebar', 'closed');
}

/** The link of a board in the list. */
export const boardLink = (page: Page, title: string): Locator =>
  sidebar(page).getByRole('link', { name: title, exact: true });

/** The search of the workspace opened from the sidebar's button, `words` typed in it. */
export async function searchFromSidebar(page: Page, words: string): Promise<void> {
  await showSidebar(page);
  await sidebar(page).getByTestId('sidebar-open-search').click();
  await page.getByTestId('search-field').fill(words);
}

/** A place the open search offers in `section` (`jumps`, `more`) whose title holds `title`. */
export const searchPlace = (page: Page, section: 'jumps' | 'more', title: string): Locator =>
  page.getByTestId(`search-${section}`).locator('[data-search-place]', {
    has: page.locator('[data-place-title]', { hasText: title }),
  });

/** A category of the list, by its name: the box with its heading and its boards. */
export function category(page: Page, name: string): Locator {
  const exactly = new RegExp(`^\\s*${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*$`);
  return sidebar(page)
    .locator('[data-category]')
    .filter({ has: page.locator('[data-category-toggle]', { hasText: exactly }) });
}

/** The heading of a category: the button that folds and unfolds it. */
export const categoryToggle = (page: Page, name: string): Locator =>
  category(page, name).locator('[data-category-toggle]');

/** The titles of the boards a category shows, top to bottom. */
export async function boardsIn(page: Page, name: string): Promise<string[]> {
  return category(page, name)
    .getByRole('link')
    .evaluateAll((links) =>
      // The title is the last part of a link; before it stands the icon.
      links.map((link) => (link.lastElementChild?.textContent ?? '').trim()),
    );
}

/** The names of the categories, top to bottom. */
export async function categories(page: Page): Promise<string[]> {
  return sidebar(page)
    .locator('[data-category-toggle]')
    .evaluateAll((buttons) => buttons.map((button) => button.textContent.trim()));
}

/** Unfolds a part of a panel that folds (`FoldHeading`) by its button, unless it shows already. */
export async function unfold(toggle: Locator): Promise<void> {
  await expect(async () => {
    if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
    await expect(toggle).toHaveAttribute('aria-expanded', 'true', { timeout: 1000 });
  }).toPass();
}

/** Opens the "…" menu of a board or a category and presses one of its lines. */
export async function chooseFromMenu(page: Page, menu: Locator, action: string): Promise<void> {
  await menu.click();
  await page.locator(`[data-action="${action}"]`).click();
}

export const boardMenu = (page: Page, title: string): Locator =>
  sidebar(page).getByRole('button', { name: `Menu of the board ${title}`, exact: true });

export const categoryMenu = (page: Page, name: string): Locator =>
  sidebar(page).getByRole('button', { name: `Menu of the category ${name}`, exact: true });

/** What shows of undo in the top bar: its own button, or on a phone the bar's menu that holds it. */
export const undoInBar = (page: Page): Locator =>
  topBar(page)
    .getByTestId(/^(undo|bar-menu)$/)
    .filter({ visible: true });

export type BarCommand =
  | 'undo'
  | 'redo'
  | 'card-trash'
  | 'page-trash'
  | 'unit-trash'
  | 'share'
  | 'share-wiki'
  | 'share-course'
  | 'edit-wiki'
  | 'delete-wiki'
  | 'add-meeting'
  | 'add-exam'
  | 'edit-course'
  | 'delete-course'
  | 'diary-rename'
  | 'diary-trash'
  | 'diary-delete';

/** The buttons of the bar whose test identifiers are not the names of their lines in "…". */
const BAR_BUTTONS: Partial<Record<BarCommand, string>> = {
  'card-trash': 'open-card-trash',
  'page-trash': 'open-page-trash',
  'unit-trash': 'open-unit-trash',
  share: 'share-board',
};

/** Container menus in a wide bar that fold directly into `bar-menu` in a narrow pane. */
const BAR_MENUS: Partial<Record<BarCommand, { menu: string; action: string }>> = {
  'edit-wiki': { menu: 'wiki-menu', action: 'edit-wiki' },
  'delete-wiki': { menu: 'wiki-menu', action: 'delete-wiki' },
  'add-meeting': { menu: 'course-menu', action: 'add-meeting' },
  'add-exam': { menu: 'course-menu', action: 'add-exam' },
  'edit-course': { menu: 'course-menu', action: 'edit-course' },
  'delete-course': { menu: 'course-menu', action: 'delete-course' },
  'diary-rename': { menu: 'diary-menu', action: 'rename' },
  'diary-trash': { menu: 'diary-menu', action: 'trash' },
  'diary-delete': { menu: 'diary-menu', action: 'delete' },
};

/** Commands whose narrow `bar-menu` action id differs from the `BarCommand` name. */
const NARROW_ACTIONS: Partial<Record<BarCommand, string>> = {
  'share-wiki': 'share',
  'share-course': 'share',
  'diary-rename': 'rename',
  'diary-trash': 'trash',
  'diary-delete': 'delete',
};

/**
 * Undo, redo, trash, sharing, or container management actions from `TopBar`:
 * their own buttons or container menu where the pane has room, else the lines
 * of `bar-menu` ("…") on a narrow pane.
 */
export async function pressInBar(page: Page, command: BarCommand): Promise<void> {
  const bar = topBar(page);
  const viaMenu = BAR_MENUS[command];
  const wideTarget = viaMenu
    ? bar.getByTestId(viaMenu.menu)
    : bar.getByTestId(BAR_BUTTONS[command] ?? command);
  const barMenu = bar.getByTestId('bar-menu');
  await expect(wideTarget).toBeAttached();
  await expect(barMenu.or(wideTarget).filter({ visible: true })).toBeVisible();
  if (await barMenu.isVisible()) {
    await chooseFromMenu(page, barMenu, NARROW_ACTIONS[command] ?? command);
    return;
  }
  if (viaMenu) await chooseFromMenu(page, wideTarget, viaMenu.action);
  else await wideTarget.click();
}

/**
 * The lines of a container's menu in the top bar (`menu`, such as `wiki-menu`), opened
 * where the pane has room, else "…" (`bar-menu`), which holds the same lines among the
 * bar's own; closed again. `narrow` tells which was opened.
 */
export async function barMenuLines(
  page: Page,
  menu: string,
): Promise<{ actions: string[]; narrow: boolean }> {
  const bar = topBar(page);
  const wide = bar.getByTestId(menu);
  const barMenu = bar.getByTestId('bar-menu');
  await expect(wide).toBeAttached();
  await expect(barMenu.or(wide).filter({ visible: true })).toBeVisible();
  const narrow = await barMenu.isVisible();
  await (narrow ? barMenu : wide).click();
  const lines = page.locator('[role="menuitem"][data-action]');
  await expect(lines.first()).toBeVisible();
  const actions = await lines.evaluateAll((all) =>
    all.map((line) => line.getAttribute('data-action') ?? ''),
  );
  await page.keyboard.press('Escape');
  await expect(lines).toHaveCount(0);
  return { actions, narrow };
}

export async function nextFrame(page: Page): Promise<void> {
  await page.evaluate(
    () =>
      new Promise((resolve) => {
        requestAnimationFrame(resolve);
      }),
  );
}

export interface Point {
  x: number;
  y: number;
}

/** A point on an element as it lies now: a third across, `down` of the way from its top. */
export async function pointOn(locator: Locator, down = 0.5): Promise<Point> {
  const box = await locator.boundingBox();
  if (!box) throw new Error('the element is not on the page');
  return { x: box.x + box.width / 3, y: box.y + box.height * down };
}

/** One finger, moved by touch events sent to the browser as a touch screen would send them. */
export class Finger {
  readonly #client: CDPSession;
  readonly #page: Page;
  #at: Point = { x: 0, y: 0 };

  constructor(client: CDPSession, page: Page) {
    this.#client = client;
    this.#page = page;
  }

  static async on(page: Page): Promise<Finger> {
    return new Finger(await touchScreen(page), page);
  }

  async #send(type: 'touchStart' | 'touchMove', at: Point): Promise<void> {
    this.#at = at;
    await this.#client.send('Input.dispatchTouchEvent', {
      type,
      touchPoints: [{ x: Math.round(at.x), y: Math.round(at.y), id: 1 }],
    });
  }

  async down(at: Point): Promise<void> {
    await this.#send('touchStart', at);
  }

  /** Moves in steps, a frame apart, as a finger does. */
  async move(to: Point, steps = 8): Promise<void> {
    const from = this.#at;
    for (let step = 1; step <= steps; step += 1) {
      await this.#send('touchMove', {
        x: from.x + ((to.x - from.x) * step) / steps,
        y: from.y + ((to.y - from.y) * step) / steps,
      });
      await nextFrame(this.#page);
    }
  }

  async up(): Promise<void> {
    await this.#client.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  }
}

/**
 * What of the head is cut or spills: the name of the view on the button of
 * the views if it is cut, and how far the header and the top bar scroll
 * sideways.
 */
export async function headCuts(page: Page): Promise<{ cut: string[]; scroll: number }> {
  return page.evaluate(() => {
    const cut: string[] = [];
    const clipped = (each: Element): boolean => each.scrollWidth > each.clientWidth;
    const switcher = document.querySelector('[data-testid="view-header"] [data-tool="views"]');
    if (switcher && [...switcher.querySelectorAll('span')].some(clipped)) {
      cut.push(`${switcher.textContent.trim()} (on the button)`);
    }
    let scroll = 0;
    for (const id of ['view-header', 'top-bar']) {
      const box = document.querySelector(`[data-testid="${id}"]`);
      if (box) scroll = Math.max(scroll, box.scrollWidth - box.clientWidth);
    }
    return { cut, scroll };
  });
}
