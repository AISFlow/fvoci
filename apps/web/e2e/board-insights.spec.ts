/**
 * The insights of a board, on the app with its in-memory backend (Chromium
 * and WebKit): opened from the header of the view (its own button in a
 * desktop's row, a line of "…" on a phone); the cards of the view's filter
 * or of the whole board; the headline counts; the parts of a property as
 * bars and as a donut, by the keyboard and by the pointer; the workload,
 * the deadlines and the numbers of a number property; a part's cards
 * listed, one opened, and the view filtered to them (not where it hides
 * some of them, by the reader's quick filter too); the report copied as
 * Markdown and a chart saved as an SVG file of its own; "Back" closing it;
 * and on a phone (390 × 844) every field at least 16 px, every control at
 * least 44 px and nothing wider than the screen. The reader of a public link
 * is in `board-insights-shared.spec.ts`.
 *
 * The board is the seed's "Project schedule", on the clock and with the
 * rules of `quick-filters.spec.ts` (done: the status "Done"; due: "Period";
 * noon on Wednesday 16 December 2026 in Seoul). Its six cards:
 *
 * | card                 | status      | phase    | period            | hours | budget |
 * |----------------------|-------------|----------|-------------------|-------|--------|
 * | Agree on the scope   | Done        | Planning | 1 to 3 December   | 12    |        |
 * | Design the screens   | In progress | Planning | 4 to 10 December  | 30    | 100    |
 * | Build                | Planned     | Building | 11 to 24 December | 80    | 250.5  |
 * | Write the help pages | Planned     | Building | 11 to 18 December | 16    |        |
 * | Test                 | Planned     | Building | 28 Dec to 5 Jan   | 24    |        |
 * | Launch (milestone)   | Planned     | Launch   | 7 January         | 4     |        |
 *
 * The seed gives every card an "Owner"; "Write the help pages" and "Test"
 * are left with none here.
 */
import { readFile } from 'node:fs/promises';

import { expect, test, type Locator, type Page, type TestInfo } from '@playwright/test';

import {
  cards,
  chart,
  drill,
  header,
  insights,
  kpi,
  labels,
  marks,
  openInsights,
  tool,
} from './board-insights.support.ts';
import { dialog as cardDialog } from './kanban.support.ts';
import { clipboardPermissions, engineOf } from './keyboard.support.ts';
import { boardLink, showSidebar, topBar } from './shell.support.ts';

test.use({ timezoneId: 'Asia/Seoul', locale: 'en-US' });
test.describe.configure({ timeout: 90_000 });

/** Noon on Wednesday 16 December 2026 in Seoul. */
const NOW = new Date('2026-12-16T03:00:00Z');
const PHONE = { width: 390, height: 844 };

interface Dev {
  backend: { patchContainer(boardId: string, patch: object): Promise<unknown> };
  workspace: {
    board: {
      boardId: string;
      board: {
        cardProperties: { id: string; name: string; options: { id: string; label: string }[] }[];
      };
      cards: { id: string; title: string }[];
      setCardProperty(cardId: string, propertyId: string, value: unknown): Promise<void>;
    };
  };
}

async function showView(page: Page, name: string): Promise<void> {
  await tool(page, 'views').click();
  await page.getByRole('menuitem', { name, exact: true }).click();
  await expect(tool(page, 'views')).toHaveText(name);
}

/**
 * The seed's first board through `view`, on the held clock, with its rule
 * of done, its due date, a second number property "Budget", and two cards
 * that no one owns.
 */
async function open(page: Page, view: string): Promise<void> {
  await page.clock.setFixedTime(NOW);
  await page.goto('/');
  await expect(header(page)).toBeVisible();
  await showView(page, view);
  await page.evaluate(async () => {
    const { backend, workspace } = (window as unknown as { fvociDev: Dev }).fvociDev;
    const store = workspace.board;
    const named = (name: string) =>
      store.board.cardProperties.find((property) => property.name === name);
    const status = named('Status');
    const done = status?.options.find((option) => option.label === 'Done');
    const period = named('Period');
    const owner = named('Owner');
    if (!status || !done || !period || !owner) throw new Error('no Status, Done, Period or Owner');
    const budget = crypto.randomUUID();
    await backend.patchContainer(store.boardId, {
      dueDatePropertyId: period.id,
      doneWhen: { kind: 'option', propertyId: status.id, optionIds: [done.id] },
      updatedCardProperties: [{ id: budget, name: 'Budget', type: 'number', options: [] }],
    });
    const card = (title: string) => store.cards.find((one) => one.title === title)?.id ?? '';
    await store.setCardProperty(card('Write the help pages'), owner.id, '');
    await store.setCardProperty(card('Test'), owner.id, '');
    await store.setCardProperty(card('Design the screens'), budget, '100');
    await store.setCardProperty(card('Build'), budget, '250.5');
  });
  await expect(page.getByTestId('quick-filters').locator('[data-quick-filter]')).toHaveCount(4);
}

/** The fields of the insights whose text is smaller than 16 px. */
const smallFields = (page: Page): Promise<string[]> =>
  insights(page).evaluate((root) =>
    [...root.querySelectorAll('input, select, textarea')].flatMap((field) => {
      const size = Number.parseFloat(getComputedStyle(field).fontSize);
      return size < 16 ? [`${field.outerHTML.slice(0, 80)}: ${size}px`] : [];
    }),
  );

/** The controls of the insights shown that a finger cannot hit: less than 44 px high or wide. */
const smallTargets = (page: Page): Promise<string[]> =>
  insights(page).evaluate((root) =>
    [...root.querySelectorAll('button, select, input, [role="button"]')].flatMap((one) => {
      const box = one.getBoundingClientRect();
      if (box.width === 0 || box.height === 0) return [];
      const small = box.height < 43.5 || box.width < 43.5;
      return small ? [`${one.outerHTML.slice(0, 80)}: ${box.width}×${box.height}px`] : [];
    }),
  );

/** Whether the page or the insights are wider than the screen. */
const overflows = (page: Page): Promise<boolean> =>
  page.evaluate(() => {
    const root = document.documentElement;
    const dialog = document.querySelector('[data-testid="board-insights"]');
    const box = dialog?.getBoundingClientRect();
    const body = dialog?.querySelector('.body');
    return (
      root.scrollWidth > window.innerWidth ||
      (box !== undefined && (box.left < -0.5 || box.right > window.innerWidth + 0.5)) ||
      (dialog !== null && dialog.scrollWidth > dialog.clientWidth + 1) ||
      (body !== null && body !== undefined && body.scrollWidth > body.clientWidth + 1)
    );
  });

/** The view's filter first, its one milestone; then the whole board's headline counts. */
async function scopeAndCounts(page: Page): Promise<void> {
  await expect(insights(page).getByTestId('insights-scope-view')).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(kpi(page, 'total')).toContainText('1');
  await insights(page).getByTestId('insights-scope-all').click();
  await expect(kpi(page, 'total')).toContainText('6');
  await expect(kpi(page, 'completed')).toContainText('16.7%');
  await expect(kpi(page, 'completed')).toContainText('1 of 6');
  await expect(kpi(page, 'overdue')).toContainText('1');
  await expect(kpi(page, 'unassigned')).toContainText('2');
  await expect(kpi(page, 'subcards')).toHaveCount(0);
}

/** The parts of the status, the empty "Blocked" too, by the keyboard and the pointer, and as a donut. */
async function statusParts(page: Page): Promise<void> {
  await expect(insights(page).getByTestId('insights-group-by')).toHaveValue(/.+/);
  expect(await labels(marks(page, 'insights-bars'))).toEqual([
    'Planned: 4 (66.7%)',
    'In progress: 1 (16.7%)',
    'Blocked: 0 (0%)',
    'Done: 1 (16.7%)',
  ]);
  await marks(page, 'insights-bars').first().focus();
  await page.keyboard.press('ArrowDown');
  await expect(chart(page, 'insights-bars-readout')).toHaveText('In progress: 1 (16.7%)');
  await page.keyboard.press('Enter');
  await expect(drill(page)).toContainText('In progress: 1');
  await expect(drill(page).getByTestId('insights-drill-card')).toHaveText(['Design the screens']);
  // Of the whole board on a view with a filter of its own: the view could not show them.
  await expect(drill(page).getByTestId('insights-drill-filter')).toHaveCount(0);
  await marks(page, 'insights-bars').filter({ hasText: 'Done' }).click();
  await expect(drill(page).getByTestId('insights-drill-card')).toHaveText(['Agree on the scope']);
  await drill(page).getByTestId('insights-drill-close').click();
  await expect(drill(page)).toHaveCount(0);

  // As a donut: the empty part has no slice and no line of the legend.
  await insights(page).getByTestId('insights-chart-donut').click();
  await expect(chart(page, 'insights-bars')).toHaveCount(0);
  expect(await labels(marks(page, 'insights-donut'))).toEqual([
    'Planned: 4 (66.7%)',
    'In progress: 1 (16.7%)',
    'Done: 1 (16.7%)',
  ]);
  await marks(page, 'insights-donut').first().click();
  await expect(drill(page).getByTestId('insights-drill-card')).toHaveCount(4);
  await insights(page).getByTestId('insights-chart-bar').click();
}

/** By the phase, and its numbers: the hours, then the budget. */
async function phaseAndNumbers(page: Page): Promise<void> {
  await insights(page).getByTestId('insights-group-by').selectOption({ label: 'Phase' });
  expect(await labels(marks(page, 'insights-bars'))).toEqual([
    'Planning: 2 (33.3%)',
    'Building: 3 (50%)',
    'Launch: 1 (16.7%)',
  ]);
  const rows = insights(page).getByTestId('insights-numbers-table').locator('tbody tr');
  await expect(insights(page).getByTestId('insights-number-property')).toHaveValue(/.+/);
  const cells = (at: number): Locator => rows.nth(at).locator('th, td');
  await expect(cells(0)).toHaveText(['All', '6', '0', '166', '27.67', '20', '13–28.5', '4', '80']);
  await expect(cells(1)).toHaveText([
    'Planning',
    '2',
    '0',
    '42',
    '21',
    '21',
    '16.5–25.5',
    '12',
    '30',
  ]);
  await insights(page).getByTestId('insights-number-property').selectOption({ label: 'Budget' });
  await expect(cells(0)).toHaveText([
    'All',
    '2',
    '4',
    '350.5',
    '175.25',
    '175.25',
    '137.63–212.88',
    '100',
    '250.5',
  ]);
  await expect(cells(3)).toHaveText(['Launch', '0', '1', '—', '—', '—', '—', '—', '—']);
}

/** The workload of each owner, the most cards first and no one last, and the deadlines. */
async function workloadAndDeadlines(page: Page): Promise<void> {
  await expect(marks(page, 'insights-workload-bars')).toHaveCount(4);
  await expect(marks(page, 'insights-workload-bars').first()).toHaveAttribute(
    'aria-label',
    /: 2 \(33\.3%\)/,
  );
  await expect(marks(page, 'insights-workload-bars').last()).toHaveAttribute(
    'aria-label',
    /^Unassigned: 2 \(33\.3%\)/,
  );
  expect(await labels(marks(page, 'insights-deadline-bars'))).toEqual([
    'Overdue: 1 (20%)',
    'Today: 0 (0%)',
    'This week: 1 (20%)',
    'Next 30 days: 3 (60%)',
    'Later: 0 (0%)',
    'No date: 0 (0%)',
  ]);
  await expect(insights(page).getByTestId('insights-done-left-out')).toHaveText(
    'Done cards left out: 1',
  );
}

/** A stacked bar by the keyboard: right moves to its first part, Enter lists that part alone. */
async function workloadPartByKeys(page: Page): Promise<void> {
  const split = insights(page).getByTestId('insights-status-property');
  await split.selectOption({ label: 'Phase' });
  const rows = marks(page, 'insights-workload-bars');
  const parts = await rows.evaluateAll((all) =>
    all.map((row) => row.querySelectorAll('[data-part]').length),
  );
  const stacked = rows.nth(parts.findIndex((count) => count > 1));
  await stacked.focus();
  await page.keyboard.press('ArrowRight');
  const readout = chart(page, 'insights-workload-bars-readout');
  await expect(readout).toHaveText(/ · [^:]+: 1 \(16\.7%\)$/);
  await page.keyboard.press('Enter');
  await expect(drill(page).getByTestId('insights-drill-card')).toHaveCount(1);
  await expect(stacked.locator('[data-part]').first()).toHaveClass(/picked/);
  await page.keyboard.press('ArrowLeft');
  await expect(readout).toHaveText(/: 2 \(33\.3%\) — /);
  await page.keyboard.press('Enter');
  await expect(drill(page).getByTestId('insights-drill-card')).toHaveCount(2);
  await drill(page).getByTestId('insights-drill-close').click();
  await split.selectOption({ label: 'Status' });
}

/** The report on the clipboard. */
async function reportCopied(page: Page): Promise<void> {
  await insights(page).getByTestId('insights-copy-markdown').click();
  await expect(insights(page).getByTestId('insights-status')).toHaveText(
    'The Markdown report is on the clipboard.',
  );
  const report = await page.evaluate(() => navigator.clipboard.readText());
  expect(report.startsWith('# Project schedule — insights\n')).toBe(true);
  expect(report).toContain('Cards counted: All board cards');
  expect(report).toContain('## Distribution: Phase');
  expect(report).toContain('| Building | 3 | 50% |');
  expect(report).toContain('| Overdue | 1 |');
  expect(report).toContain('## Numbers: Budget');
}

/** The chart as a file of its own: one namespace, plain colours, nothing of the page. */
async function chartSaved(page: Page, info: TestInfo): Promise<void> {
  const saving = page.waitForEvent('download');
  await insights(page).getByTestId('insights-distribution-svg').click();
  const saved = await saving;
  expect(saved.suggestedFilename()).toMatch(/\.svg$/);
  const file = info.outputPath('distribution.svg');
  await saved.saveAs(file);
  const svg = await readFile(file, 'utf8');
  expect(svg.startsWith('<?xml version="1.0" encoding="UTF-8"?>\n<svg')).toBe(true);
  expect(svg.match(/xmlns="http:\/\/www\.w3\.org\/2000\/svg"/g)).toHaveLength(1);
  expect(svg).not.toContain('var(');
  expect(svg).not.toMatch(/\s(class|style|role|tabindex|data-[a-z]+)=/);
  expect(svg).toContain('<title>');
  // The labels keep their anchor at the end of their column, before the bars.
  expect(svg).toMatch(/<text[^>]*text-anchor="end"[^>]*>\s*Planning\s*<\/text>/);
  const fills = [...svg.matchAll(/\sfill="([^"]*)"/g)].map((found) => found[1]);
  expect(fills.length).toBeGreaterThan(3);
  expect(fills.every((fill) => /^(#[0-9a-f]{6}|none)$/.test(fill ?? ''))).toBe(true);
  expect(
    await page.evaluate(
      (text) =>
        new DOMParser().parseFromString(text, 'image/svg+xml').querySelector('parsererror') ===
        null,
      svg,
    ),
  ).toBe(true);
  // The status line names the file as the page saved it; WebKit's download writes its spaces as "_".
  const name = 'Project schedule Distribution by Phase.svg';
  await expect(insights(page).getByTestId('insights-status')).toHaveText(`Saved: ${name}`);
  expect([name, name.replaceAll(' ', '_')]).toContain(saved.suggestedFilename());
}

/** "Back" closes the insights on the board as it was; a part's card opened takes their place, and "Back" closes it. */
async function cardOpened(page: Page, before: string): Promise<void> {
  await page.goBack();
  await expect(insights(page)).toHaveCount(0);
  await expect(header(page)).toBeVisible();
  expect(page.url()).toBe(before);

  // A part's card opened: the insights give way to it, and "Back" closes it.
  await openInsights(page, 'row');
  await insights(page).getByTestId('insights-scope-all').click();
  await marks(page, 'insights-deadline-bars').first().click();
  await drill(page).getByTestId('insights-drill-card').filter({ hasText: 'Design' }).click();
  await expect(cardDialog(page)).toBeVisible();
  await expect(cardDialog(page)).toContainText('Design the screens');
  await expect(insights(page)).toHaveCount(0);
  await page.goBack();
  await expect(cardDialog(page)).toHaveCount(0);
  await expect(insights(page)).toHaveCount(0);
  expect(page.url()).toBe(before);
}

/**
 * The view narrowed to a part's cards, the choices made before kept while the board is open;
 * not where the reader's quick filter hides some of them, which narrowing the view leaves on.
 */
async function viewNarrowed(page: Page): Promise<void> {
  await showView(page, 'Task table');
  await expect(cards(page)).toHaveCount(6);
  const notDone = page
    .getByTestId('quick-filters')
    .getByRole('button', { name: 'Not done', exact: true });
  await notDone.click();
  await expect(cards(page)).toHaveCount(5);
  await openInsights(page, 'row');
  await insights(page).getByTestId('insights-group-by').selectOption({ label: 'Status' });
  await marks(page, 'insights-bars').filter({ hasText: 'Done' }).click();
  await expect(drill(page).getByTestId('insights-drill-card')).toHaveText(['Agree on the scope']);
  await expect(drill(page).getByTestId('insights-drill-filter')).toHaveCount(0);
  await marks(page, 'insights-bars').filter({ hasText: 'Planned' }).click();
  await expect(drill(page).getByTestId('insights-drill-filter')).toBeVisible();
  await page.goBack();
  await expect(insights(page)).toHaveCount(0);
  await notDone.click();
  await expect(cards(page)).toHaveCount(6);

  await openInsights(page, 'row');
  // The choices made before are kept while the board is open: back to the status.
  await expect(insights(page).getByTestId('insights-scope-all')).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await insights(page).getByTestId('insights-scope-view').click();
  await insights(page).getByTestId('insights-group-by').selectOption({ label: 'Status' });
  await marks(page, 'insights-bars').filter({ hasText: 'Done' }).click();
  await drill(page).getByTestId('insights-drill-filter').click();
  await expect(insights(page)).toHaveCount(0);
  await expect(cards(page)).toHaveCount(1);
  await expect(cards(page)).toContainText('Agree on the scope');
}

test('the board in counts and charts, its parts listed, reported and saved (desktop)', async ({
  page,
}, info) => {
  test.skip(info.project.name !== 'desktop', 'the row of a desktop');
  await page.context().grantPermissions(clipboardPermissions(engineOf(page) ?? 'chromium'));
  await open(page, 'Milestones');
  await expect(cards(page)).toHaveCount(1);
  const before = page.url();
  await openInsights(page, 'row');
  await expect(insights(page)).toHaveAttribute('data-frame', 'dialog');

  await scopeAndCounts(page);
  await statusParts(page);
  await phaseAndNumbers(page);
  await workloadAndDeadlines(page);
  await workloadPartByKeys(page);
  await reportCopied(page);
  await chartSaved(page, info);
  await cardOpened(page, before);
  await viewNarrowed(page);
});

test('insights asked for on one board, still loading, never open on the next', async ({
  page,
}, info) => {
  test.skip(info.project.name !== 'desktop', 'the row of a desktop');
  // The dialog's chunk is held until the reader has gone to another board.
  let release = (): void => undefined;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route('**/static/BoardInsightsDialog-*.js', async (route) => {
    await held;
    await route.continue();
  });
  await page.goto('/');
  await expect(header(page)).toBeVisible();
  await tool(page, 'insights').click();
  await showSidebar(page);
  await boardLink(page, 'Issue tracker').click();
  await expect(topBar(page).getByTestId('board-title')).toHaveValue('Issue tracker');
  const arrived = page.waitForResponse('**/static/BoardInsightsDialog-*.js');
  release();
  await arrived;
  // Given the chunk a moment to mount whatever it would: nothing opens here.
  await page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
  );
  await expect(insights(page)).toHaveCount(0);
  // Asked for here, they open on this board.
  await openInsights(page, 'auto');
  await expect(insights(page)).toContainText('Issue tracker');
});

test('the insights on a phone: one column a finger can use, closed by "Back"', async ({
  page,
}, info) => {
  test.skip(info.project.name !== 'mobile', 'a phone');
  await page.setViewportSize(PHONE);
  await open(page, 'Task table');
  const before = page.url();
  await openInsights(page, 'menu');
  await expect(insights(page)).toHaveAttribute('data-frame', 'full');
  await expect(kpi(page, 'total')).toContainText('6');
  expect(await smallFields(page)).toEqual([]);
  expect(await smallTargets(page)).toEqual([]);
  expect(await overflows(page)).toBe(false);

  await marks(page, 'insights-bars').filter({ hasText: 'Planned' }).click();
  await expect(drill(page).getByTestId('insights-drill-card')).toHaveCount(4);
  expect(await smallTargets(page)).toEqual([]);
  expect(await overflows(page)).toBe(false);

  await insights(page).getByTestId('insights-chart-donut').click();
  await expect(marks(page, 'insights-donut')).toHaveCount(3);
  expect(await smallTargets(page)).toEqual([]);
  expect(await overflows(page)).toBe(false);

  await insights(page).getByTestId('insights-group-by').selectOption({ label: 'Owner' });
  await expect(insights(page).getByTestId('insights-chart-bar')).toHaveAttribute(
    'aria-pressed',
    'false',
  );
  await insights(page).getByTestId('insights-numbers').scrollIntoViewIfNeeded();
  expect(await smallFields(page)).toEqual([]);
  expect(await overflows(page)).toBe(false);

  await page.goBack();
  await expect(insights(page)).toHaveCount(0);
  await expect(header(page)).toBeVisible();
  expect(page.url()).toBe(before);
});
