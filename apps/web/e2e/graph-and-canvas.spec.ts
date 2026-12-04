/**
 * The knowledge graph of a workspace and the canvas view of a board, on the
 * in-memory backend: the sidebar opens the graph at its own address, the
 * chips narrow it, a search picks a node whose summary opens it, and two
 * relations of different kinds between two cards are two lines; a canvas
 * view draws the cards, a drag moves one and is written to the view (and
 * undone) and moves no other, Tab to a card out of sight moves the plane
 * (the surface never scrolls), and a double-click on empty space makes a
 * card, which opens only for a reader still on the board. Neither screen is
 * wider than a 390-pixel phone.
 */
import { expect, test, type Page } from '@playwright/test';

import { boardPath, ON_A_CARD, placeOf as placeOfAddress, WORKSPACE } from './address.ts';
import { storedFields } from './gantt.support.ts';
import { dialog, openView, undo } from './kanban.support.ts';
import { openApp, showSidebar } from './shell.support.ts';

const WELCOME = ['Getting started with fvoci', 'Board'] as const;
const GRAPH = new RegExp(`/w/${WORKSPACE}/graph$`);

const nodes = (page: Page) => page.getByTestId('graph-node');
const cards = (page: Page) => page.getByTestId('canvas-card');

/** How much wider than the window the page is: 0 where nothing sticks out. */
async function overflow(page: Page): Promise<number> {
  return page.evaluate(() => {
    const root = document.scrollingElement ?? document.documentElement;
    return root.scrollWidth - root.clientWidth;
  });
}

async function openGraph(page: Page): Promise<void> {
  await openApp(page);
  await showSidebar(page);
  await page.getByTestId('open-graph').click();
  await expect(page).toHaveURL(GRAPH);
  await expect(page.getByTestId('graph-picture')).toBeVisible();
  await expect(nodes(page).first()).toBeAttached();
}

/**
 * A canvas view added to the welcome board, its cards drawn, and the menu it was added
 * from gone: on a phone its sheet fades out over the plane, and takes a pointer meant
 * for the plane while it does.
 */
async function openCanvas(page: Page, info: Parameters<typeof openView>[1]): Promise<void> {
  await openView(page, info, ...WELCOME);
  await page.getByTestId('view-header').locator('[data-tool="views"]').click();
  const add = page.getByRole('menuitem', { name: 'Add canvas view' });
  await add.click();
  await expect(page.getByTestId('canvas-surface')).toBeVisible();
  await expect(cards(page).first()).toBeVisible();
  await expect(add).toBeHidden();
}

/** Where a card is drawn on the plane: the offset of its transform, as the browser computes it. */
async function placeOf(page: Page, cardId: string): Promise<string> {
  return page.locator(`[data-canvas-card="${cardId}"]`).evaluate((element) => {
    const matrix = new DOMMatrixReadOnly(getComputedStyle(element).transform);
    return `${String(matrix.e)},${String(matrix.f)}`;
  });
}

/** Where every card is drawn, by its identifier. */
async function places(page: Page): Promise<Record<string, string>> {
  return cards(page).evaluateAll((all) =>
    Object.fromEntries(
      all.map((element) => {
        const matrix = new DOMMatrixReadOnly(getComputedStyle(element).transform);
        const id = element instanceof HTMLElement ? (element.dataset.canvasCard ?? '') : '';
        return [id, `${String(matrix.e)},${String(matrix.f)}`];
      }),
    ),
  );
}

/** Drags the first card by `dx`, `dy` pixels of the screen: the card's identifier. */
async function dragFirstCard(page: Page, dx: number, dy: number): Promise<string> {
  const first = cards(page).first();
  const cardId = await first.getAttribute('data-canvas-card');
  const box = await first.boundingBox();
  if (!cardId || !box) throw new Error('the card is not drawn');
  await page.mouse.move(box.x + 20, box.y + 20);
  await page.mouse.down();
  await page.mouse.move(box.x + 20 + dx, box.y + 20 + dy, { steps: 6 });
  await page.mouse.up();
  return cardId;
}

/** Goes to an address of the app as a link would, without loading the page again. */
async function goTo(page: Page, address: string): Promise<void> {
  await page.evaluate((to) => {
    history.pushState({}, '', to);
    window.dispatchEvent(new PopStateEvent('popstate'));
  }, address);
}

/** A point of the canvas below every card, clear of the tools at its top. */
async function emptySpot(page: Page): Promise<{ x: number; y: number }> {
  const surface = await page.getByTestId('canvas-surface').boundingBox();
  if (!surface) throw new Error('the canvas is not drawn');
  const bottoms = await cards(page).evaluateAll((all) =>
    all.map((element) => element.getBoundingClientRect().bottom),
  );
  const lowest = Math.max(...bottoms);
  const bottom = surface.y + surface.height;
  if (bottom - lowest < 40) throw new Error('the canvas has no empty space below its cards');
  return { x: surface.x + surface.width / 2, y: (lowest + bottom) / 2 };
}

test('the sidebar opens the graph, whose chips narrow it and whose search opens a card', async ({
  page,
}) => {
  await openGraph(page);
  const all = await nodes(page).count();
  expect(all).toBeGreaterThan(3);
  await expect(page.getByTestId('graph-filter-all')).toHaveAttribute('aria-checked', 'true');

  // Boards: boards and their cards only.
  await page.getByTestId('graph-filter-boards').click();
  await expect(page.getByTestId('graph-filter-boards')).toHaveAttribute('aria-checked', 'true');
  await expect
    .poll(async () =>
      nodes(page).evaluateAll((all) => all.map((node) => node.getAttribute('data-kind'))),
    )
    .not.toContainEqual(expect.stringMatching(/^(wiki|page|course|unit)$/));
  await page.getByTestId('graph-filter-all').click();
  await expect.poll(() => nodes(page).count()).toBe(all);

  // A search that matches nothing says so; one that does picks the node, whose summary opens it.
  const search = page.getByTestId('graph-search');
  await search.fill('no such node anywhere');
  await search.press('Enter');
  await expect(page.getByTestId('graph-search-none')).toBeVisible();
  await search.fill('open a card');
  await search.press('Enter');
  await expect(page.getByTestId('graph-search-none')).toBeHidden();
  await expect(page.getByTestId('graph-summary-title')).toHaveText('Open a card');
  // Closed, the summary comes back with a press on the node in the picture.
  const picked = await page
    .locator('[data-testid="graph-node"][data-selected]')
    .getAttribute('data-node-id');
  await page.getByRole('button', { name: 'Close summary' }).click();
  await expect(page.getByTestId('graph-summary')).toBeHidden();
  await page.locator(`[data-node-id="${picked ?? ''}"] circle`).click();
  await expect(page.getByTestId('graph-summary-title')).toHaveText('Open a card');
  await page.getByTestId('graph-open').click();
  await expect(page).toHaveURL(ON_A_CARD);
  await expect(dialog(page)).toContainText('Open a card');
});

test('a canvas view draws the cards, and a drag moves one, is kept and is undone', async ({
  page,
}, info) => {
  await openCanvas(page, info);
  const first = cards(page).first();
  const cardId = await first.getAttribute('data-canvas-card');
  if (!cardId) throw new Error('a card without an identifier');
  const before = await placeOf(page, cardId);

  const box = await first.boundingBox();
  if (!box) throw new Error('the card is not drawn');
  await page.mouse.move(box.x + 20, box.y + 20);
  await page.mouse.down();
  await page.mouse.move(box.x + 80, box.y + 140, { steps: 8 });
  await page.mouse.up();
  await expect.poll(() => placeOf(page, cardId)).not.toBe(before);
  // A drag is not a press: the card did not open.
  await expect(page).not.toHaveURL(ON_A_CARD);
  await expect
    .poll(async () => {
      const stored = (await storedFields(page)).canvasPositions;
      return typeof stored === 'object' && stored !== null ? Object.keys(stored) : [];
    })
    .toContain(cardId);

  await undo(page);
  await expect.poll(() => placeOf(page, cardId)).toBe(before);
  // A press that does not move opens the card.
  await first.click();
  await expect(page).toHaveURL(ON_A_CARD);
  await expect(dialog(page)).toBeVisible();
});

test('two relations of different kinds between the same two cards are two lines', async ({
  page,
}) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await openApp(page);
  // The graph answers, besides its own edges, two relations from one card to another.
  await page.evaluate(() => {
    type Graph = { nodes: { id: string; kind: string }[]; edges: unknown[] };
    type Graphs = { read: (...args: unknown[]) => Promise<Graph> };
    const graphs = (window as unknown as { fvociDev: { backend: { graph: Graphs } } }).fvociDev
      .backend.graph;
    const read = graphs.read.bind(graphs);
    graphs.read = async (...args: unknown[]) => {
      const answer = await read(...args);
      const [from, to] = answer.nodes.filter((node) => node.kind === 'card');
      if (!from || !to) return answer;
      const relation = (relationKind: string) => ({
        sourceId: from.id,
        targetId: to.id,
        kind: 'card_relation',
        relationKind,
      });
      return { ...answer, edges: [...answer.edges, relation('fs'), relation('ss')] };
    };
  });
  await showSidebar(page);
  await page.getByTestId('open-graph').click();
  await expect(page).toHaveURL(GRAPH);
  await expect(nodes(page).first()).toBeAttached();
  const parallel = page.locator('[data-testid="graph-picture"] line[data-edge]');
  await expect
    .poll(async () => {
      const keys = await parallel.evaluateAll((lines) =>
        lines.map((line) => line.getAttribute('data-edge')),
      );
      return Math.max(0, ...keys.map((key) => keys.filter((other) => other === key).length));
    })
    .toBeGreaterThanOrEqual(2);
  // Narrowed and widened again, the picture is drawn anew each time.
  await page.getByTestId('graph-filter-boards').click();
  await expect(page.getByTestId('graph-filter-boards')).toHaveAttribute('aria-checked', 'true');
  await page.getByTestId('graph-filter-all').click();
  await expect(nodes(page).first()).toBeAttached();
  expect(errors).toEqual([]);
});

test('a card moved leaves every other card where it was drawn', async ({ page }, info) => {
  await openCanvas(page, info);
  const before = await places(page);
  const moved = await dragFirstCard(page, 13, 9);
  await expect.poll(async () => (await places(page))[moved]).not.toBe(before[moved]);
  const after = await places(page);
  const others = Object.keys(before).filter((id) => id !== moved);
  expect(others.length).toBeGreaterThan(3);
  for (const id of others) expect(after[id], id).toBe(before[id]);
});

test('Tab to a card out of sight moves the plane to it, and the surface does not scroll', async ({
  page,
}, info) => {
  await openCanvas(page, info);
  // As near as it goes: most cards are out of sight, some to the left of it and above.
  const surface = page.getByTestId('canvas-surface');
  for (let step = 0; step < 16 && (await surface.getAttribute('data-zoom')) !== '4'; step += 1) {
    await page.getByTestId('canvas-zoom-in').click();
  }
  await expect(surface).toHaveAttribute('data-zoom', '4');
  const total = await cards(page).count();
  const plane = () =>
    page.getByTestId('canvas-surface').evaluate((surface) => surface.style.backgroundPosition);
  const first = await plane();
  await cards(page).first().focus();
  for (let step = 1; step < total; step += 1) {
    await page.keyboard.press('Tab');
    await expect
      .poll(() =>
        page.evaluate(() => {
          const surface = document.querySelector<HTMLElement>('[data-testid="canvas-surface"]');
          const card = document.activeElement;
          if (!surface || !(card instanceof HTMLElement) || !card.dataset.canvasCard) return 'lost';
          const outer = surface.getBoundingClientRect();
          const box = card.getBoundingClientRect();
          const inSight =
            box.right > outer.left &&
            box.left < outer.right &&
            box.bottom > outer.top &&
            box.top < outer.bottom;
          return `${String(surface.scrollLeft)},${String(surface.scrollTop)} ${String(inSight)}`;
        }),
      )
      .toBe('0,0 true');
  }
  // The plane moved to bring the cards in sight.
  expect(await plane()).not.toBe(first);
});

test('a card made on a canvas does not open on a board gone to meanwhile', async ({
  page,
}, info) => {
  await openCanvas(page, info);
  const { boardId, viewId } = placeOfAddress(page.url());
  const other = await page.evaluate(async (workspaceId) => {
    type Backend = { boards(id: string): Promise<{ id: string; title: string }[]> };
    const { backend } = (window as unknown as { fvociDev: { backend: Backend } }).fvociDev;
    const boards = await backend.boards(workspaceId);
    return boards.find((board) => board.title === 'Project schedule')?.id ?? '';
  }, WORKSPACE);
  expect(other).not.toBe('');
  // The writes of the view wait until they are let go.
  await page.evaluate(() => {
    type Backend = { patchView: (...args: unknown[]) => Promise<unknown> };
    const dev = window as unknown as { fvociDev: { backend: Backend }; heldWrites: (() => void)[] };
    const { backend } = dev.fvociDev;
    const send = backend.patchView.bind(backend);
    dev.heldWrites = [];
    backend.patchView = (...args: unknown[]) =>
      new Promise((resolve, reject) => {
        dev.heldWrites.push(() => {
          send(...args).then(resolve, reject);
        });
      });
  });
  const count = await cards(page).count();
  const empty = await emptySpot(page);
  await page.mouse.dblclick(empty.x, empty.y);
  await page.waitForFunction(
    () => (window as unknown as { heldWrites: unknown[] }).heldWrites.length > 0,
  );
  await goTo(page, boardPath(other));
  await expect(page).toHaveURL(new RegExp(other));
  await page.evaluate(() => {
    for (const write of (window as unknown as { heldWrites: (() => void)[] }).heldWrites) write();
  });
  // The card has its place on the canvas it was made on, and opens nowhere.
  await expect
    .poll(() =>
      page.evaluate(
        async ([board, view]) => {
          type Backend = {
            views(id: string): Promise<{ id: string; fields: Record<string, unknown> }[]>;
          };
          const { backend } = (window as unknown as { fvociDev: { backend: Backend } }).fvociDev;
          const stored = (await backend.views(board)).find((one) => one.id === view);
          const placed = stored?.fields.canvasPositions;
          return typeof placed === 'object' && placed !== null ? Object.keys(placed).length : 0;
        },
        [boardId, viewId] as const,
      ),
    )
    .toBe(1);
  await expect(page).toHaveURL(new RegExp(`${other}(/[^/]+)?$`));
  expect(placeOfAddress(page.url()).cardId).toBe('');
  await expect(dialog(page)).toBeHidden();
  expect(count).toBeGreaterThan(0);
});

test('a double-click on empty space makes a card there and opens it', async ({ page }, info) => {
  await openCanvas(page, info);
  const count = await cards(page).count();
  const empty = await emptySpot(page);
  await page.mouse.dblclick(empty.x, empty.y);
  await expect(page).toHaveURL(ON_A_CARD);
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(cards(page)).toHaveCount(count + 1);
});

test('neither the graph nor a canvas is wider than a phone', async ({ page }, info) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openGraph(page);
  expect(await overflow(page)).toBe(0);
  await openCanvas(page, info);
  expect(await overflow(page)).toBe(0);
  await expect(page.getByTestId('canvas-toolbar')).toBeInViewport();
});
