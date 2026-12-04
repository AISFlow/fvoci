/**
 * Print and PDF stylesheet (`src/styles/print.css`) verified end to end under
 * `@media print` (`page.emulateMedia({ media: 'print' })`) across wiki pages
 * (with dark-mode Mermaid diagrams and embedded board views), scheduled course
 * units, board views (Kanban + Table) with non-card dialogs, open card dialogs,
 * and diary pages (including saved moods and folded past-year entries).
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { boardPath, WORKSPACE } from './address.ts';
import { diaryPage, MORNING, openDiary, year } from './diary.support.ts';
import { openApp, showSidebar, sidebar, strip } from './shell.support.ts';
import { goInside, wikiPath, wikiScreen } from './wiki.support.ts';

interface PrintBoard {
  id: string;
  title: string;
  cardProperties: { id: string; name: string; type: string; options: { id: string }[] }[];
}

interface PrintView {
  id: string;
  title: string;
  fields: { viewType: string };
}

interface PrintDev {
  backend: {
    boards(workspaceId: string): Promise<PrintBoard[]>;
    views(boardId: string): Promise<PrintView[]>;
    createCard(
      boardId: string,
      draft: { title: string; body: object; properties?: Record<string, unknown> },
    ): Promise<{ id: string }>;
    wiki: {
      createWiki(
        workspaceId: string,
        draft: { title: string; visibility: 'open' | 'private' },
      ): Promise<{ id: string }>;
      createPage(
        wikiId: string,
        draft: { title: string },
      ): Promise<{ id: string; updatedAt: number }>;
      patchPage(
        wikiId: string,
        pageId: string,
        patch: { body: object; readAt: number },
      ): Promise<unknown>;
    };
    course: {
      createCourse(
        workspaceId: string,
        draft: { title: string; visibility: 'open' | 'private' },
      ): Promise<{ id: string }>;
      createUnit(
        courseId: string,
        draft: {
          title: string;
          kind: 'unit';
          amount?: number;
          amountUnit?: 'minutes' | 'pages' | 'problems';
          scheduledDate?: string;
        },
      ): Promise<{ id: string; updatedAt: number }>;
      patchUnit(
        courseId: string,
        unitId: string,
        patch: { body: object; readAt: number },
      ): Promise<unknown>;
    };
    diary: {
      createEntry(diaryId: string, date: string): Promise<{ id: string; updatedAt: number }>;
      patchEntry(
        diaryId: string,
        entryId: string,
        patch: { body: object; readAt: number; mood?: string; weather?: string },
      ): Promise<unknown>;
    };
  };
}

function richLongBody(
  endMarker: string,
  extra: { mermaid?: boolean; embeddedViewId?: string } = {},
): object {
  const text = (value: string): object => ({ type: 'text', text: value });
  const paragraph = (value: string): object => ({ type: 'paragraph', content: [text(value)] });
  const filler = Array.from({ length: 34 }, (_, index) =>
    paragraph(
      `Section paragraph ${index + 1}: long-form body prose that extends well past a single viewport so multi-page print pagination lays out every line without clipping.`,
    ),
  );
  const content: object[] = [
    { type: 'heading', attrs: { level: 2 }, content: [text('Print Overview Section')] },
    {
      type: 'callout',
      attrs: { tone: 'tip' },
      content: [paragraph('Callout box preserved with exact print color adjustment.')],
    },
    {
      type: 'blockquote',
      content: [paragraph('Quoted passage kept intact across page breaks.')],
    },
    {
      type: 'codeBlock',
      attrs: { language: 'typescript' },
      content: [text('const printable = true;\nconsole.log(printable);')],
    },
    {
      type: 'table',
      content: [
        {
          type: 'tableRow',
          content: [
            { type: 'tableHeader', content: [paragraph('Item')] },
            { type: 'tableHeader', content: [paragraph('State')] },
          ],
        },
        {
          type: 'tableRow',
          content: [
            { type: 'tableCell', content: [paragraph('Print layout')] },
            { type: 'tableCell', content: [paragraph('Ready')] },
          ],
        },
      ],
    },
  ];
  if (extra.mermaid) {
    content.push({
      type: 'codeBlock',
      attrs: { language: 'mermaid' },
      content: [text('flowchart LR\n  Alpha[Start] --> Beta[Print]')],
    });
  }
  if (extra.embeddedViewId) {
    content.push({
      type: 'boardView',
      attrs: { viewId: extra.embeddedViewId },
    });
  }
  content.push(...filler, paragraph(endMarker));
  return { type: 'doc', content };
}

async function startInDarkMode(page: Page): Promise<void> {
  await page.addInitScript(() => {
    localStorage.setItem('fvoci:memory-settings', JSON.stringify({ theme: 'dark' }));
    localStorage.setItem('fvoci:display', JSON.stringify({ theme: 'dark' }));
  });
}

async function expectDarkOnScreen(page: Page): Promise<void> {
  await expect(page.locator('html')).toHaveClass(/\bdark\b/);
  const bodyBg = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  expect(bodyBg).not.toBe('rgb(255, 255, 255)');
}

async function displayOf(page: Page, selector: string): Promise<string[]> {
  return page
    .locator(selector)
    .evaluateAll((elements) => elements.map((el) => getComputedStyle(el).display));
}

async function expectShellChromeHidden(page: Page): Promise<void> {
  for (const testId of ['sidebar', 'sidebar-strip', 'top-bar', 'skip-to-main']) {
    const displays = await displayOf(page, `[data-testid="${testId}"]`);
    expect(displays.length, `${testId} is mounted`).toBeGreaterThan(0);
    expect(
      displays.every((value) => value === 'none'),
      `${testId} hidden in print`,
    ).toBe(true);
  }
}

async function svgTextLuminances(page: Page, selector: string): Promise<number[]> {
  return page.locator(selector).evaluateAll((elements) => {
    const canvas = document.createElement('canvas');
    canvas.width = 1;
    canvas.height = 1;
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    if (!ctx) throw new Error('no 2d canvas');
    return elements
      .filter((el) => el.textContent.trim() !== '')
      .map((el) => {
        const style = getComputedStyle(el);
        const raw = style.fill && style.fill !== 'none' ? style.fill : style.color;
        ctx.fillStyle = raw;
        ctx.fillRect(0, 0, 1, 1);
        const [r = 0, g = 0, b = 0] = ctx.getImageData(0, 0, 1, 1).data;
        return 0.2126 * r + 0.7152 * g + 0.0722 * b;
      });
  });
}

async function expectPaperColorsAndBreaks(page: Page, endText: Locator): Promise<void> {
  await expect(page.locator('html')).toHaveClass(/\bdark\b/);
  const paper = await page.evaluate(() => {
    const bodyStyle = getComputedStyle(document.body);
    const callout = document.querySelector('.doc-body .doc-callout');
    const calloutStyle = callout ? getComputedStyle(callout) : null;
    const heading = document.querySelector('.doc-body h2');
    const headingStyle = heading ? getComputedStyle(heading) : null;
    const quote = document.querySelector('.doc-body blockquote');
    const quoteStyle = quote ? getComputedStyle(quote) : null;
    const pre = document.querySelector('.doc-body pre');
    const preStyle = pre ? getComputedStyle(pre) : null;
    const table = document.querySelector('.doc-body table');
    const tableStyle = table ? getComputedStyle(table) : null;
    const row = document.querySelector('.doc-body table tr');
    const rowStyle = row ? getComputedStyle(row) : null;
    // Verify `.dark.dark` outranks `.dark` on scoped subtrees too.
    const scoped = document.createElement('div');
    scoped.className = 'dark';
    scoped.style.backgroundColor = 'var(--background)';
    scoped.style.color = 'var(--foreground)';
    document.body.append(scoped);
    const scopedStyle = getComputedStyle(scoped);
    const scopedBg = scopedStyle.backgroundColor;
    const scopedColor = scopedStyle.color;
    scoped.remove();
    return {
      bodyBg: bodyStyle.backgroundColor,
      bodyColor: bodyStyle.color,
      scopedBg,
      scopedColor,
      calloutPrintAdjust:
        calloutStyle?.getPropertyValue('print-color-adjust').trim() ||
        calloutStyle?.getPropertyValue('-webkit-print-color-adjust').trim() ||
        '',
      headingBreakAfter:
        headingStyle?.getPropertyValue('break-after').trim() ||
        headingStyle?.getPropertyValue('page-break-after').trim() ||
        '',
      quoteBreakInside:
        quoteStyle?.getPropertyValue('break-inside').trim() ||
        quoteStyle?.getPropertyValue('page-break-inside').trim() ||
        '',
      rowBreakInside:
        rowStyle?.getPropertyValue('break-inside').trim() ||
        rowStyle?.getPropertyValue('page-break-inside').trim() ||
        '',
      preBreakInside:
        preStyle?.getPropertyValue('break-inside').trim() ||
        preStyle?.getPropertyValue('page-break-inside').trim() ||
        '',
      tableBreakInside:
        tableStyle?.getPropertyValue('break-inside').trim() ||
        tableStyle?.getPropertyValue('page-break-inside').trim() ||
        '',
    };
  });
  expect(paper.bodyBg).toBe('rgb(255, 255, 255)');
  expect(paper.bodyColor).toBe('rgb(17, 17, 17)');
  expect(paper.scopedBg).toBe('rgb(255, 255, 255)');
  expect(paper.scopedColor).toBe('rgb(17, 17, 17)');
  expect(paper.calloutPrintAdjust).toBe('exact');
  expect(paper.headingBreakAfter).toBe('avoid');
  expect(paper.quoteBreakInside).toBe('avoid');
  expect(paper.rowBreakInside).toBe('avoid');
  expect(paper.preBreakInside).not.toBe('avoid');
  expect(paper.tableBreakInside).not.toBe('avoid');

  const endCheck = await endText.evaluate((el) => {
    const style = getComputedStyle(el);
    const rect = el.getBoundingClientRect();
    const ancestors: { tag: string; overflowY: string; maxHeight: string }[] = [];
    for (let cur: HTMLElement | null = el.parentElement; cur; cur = cur.parentElement) {
      const cs = getComputedStyle(cur);
      ancestors.push({
        tag: cur.dataset.testid ?? cur.tagName.toLowerCase(),
        overflowY: cs.overflowY,
        maxHeight: cs.maxHeight,
      });
    }
    return {
      color: style.color,
      height: rect.height,
      bottom: rect.bottom,
      viewportHeight: window.innerHeight,
      clippedAncestors: ancestors.filter(
        (item) => item.overflowY !== 'visible' || item.maxHeight !== 'none',
      ),
    };
  });
  expect(endCheck.color).toBe('rgb(17, 17, 17)');
  expect(endCheck.clippedAncestors).toEqual([]);
  expect(endCheck.height).toBeGreaterThan(0);
  expect(endCheck.bottom).toBeGreaterThan(endCheck.viewportHeight);
}

test.describe('@media print stylesheet across document surfaces', () => {
  test('prints a wiki page with embedded board view and dark-mode Mermaid diagram cleanly', async ({
    page,
  }) => {
    await startInDarkMode(page);
    await openApp(page);
    await expectDarkOnScreen(page);

    const marker = 'PRINT-END-WIKI-SENTINEL';
    const target = await page.evaluate(
      async ({ wsId }) => {
        const { backend } = (window as unknown as { fvociDev: PrintDev }).fvociDev;
        const boards = await backend.boards(wsId);
        const board = boards.find((item) => item.title === 'Project schedule');
        if (!board) throw new Error('missing Project schedule board');
        const views = await backend.views(board.id);
        const tableView = views.find((item) => item.fields.viewType === 'table') ?? views[0];
        if (!tableView) throw new Error('missing table view');
        const wiki = await backend.wiki.createWiki(wsId, {
          title: 'Print Handbook',
          visibility: 'open',
        });
        const created = await backend.wiki.createPage(wiki.id, { title: 'Architecture Guide' });
        return {
          wikiId: wiki.id,
          pageId: created.id,
          readAt: created.updatedAt,
          tableViewId: tableView.id,
        };
      },
      { wsId: WORKSPACE },
    );
    await page.evaluate(
      async ({ wikiId, pageId, readAt, body }) => {
        const { backend } = (window as unknown as { fvociDev: PrintDev }).fvociDev;
        await backend.wiki.patchPage(wikiId, pageId, { body, readAt });
      },
      {
        wikiId: target.wikiId,
        pageId: target.pageId,
        readAt: target.readAt,
        body: richLongBody(marker, { mermaid: true, embeddedViewId: target.tableViewId }),
      },
    );

    await goInside(page, wikiPath(target.wikiId, target.pageId));
    await expect(wikiScreen(page)).toBeVisible();
    const endLine = page.getByText(marker, { exact: true });
    await expect(endLine).toBeAttached();

    // Wait for both the dark-mode Mermaid SVG and embedded board view to render on screen.
    const diagram = page.locator('.doc-diagram[data-state="drawn"]').first();
    await expect(diagram.locator('svg')).toBeVisible();
    await expect(diagram).toHaveAttribute('data-diagram-dark', '');
    const darkTextLumas = await svgTextLuminances(
      page,
      '.doc-diagram[data-state="drawn"] svg text',
    );
    expect(darkTextLumas.length).toBeGreaterThan(0);
    expect(darkTextLumas.every((luma) => luma > 150)).toBe(true);

    const embeddedView = page.locator('[data-embedded-view]').first();
    await embeddedView.scrollIntoViewIfNeeded();
    const embeddedScroll = page.getByTestId('embedded-view-scroll').first();
    await expect(embeddedScroll).toBeVisible();
    const embeddedBefore = await embeddedScroll.evaluate((el) => ({
      overflowY: getComputedStyle(el).overflowY,
      maxHeight: getComputedStyle(el).maxHeight,
    }));
    expect(embeddedBefore.overflowY).toBe('auto');
    expect(embeddedBefore.maxHeight).not.toBe('none');

    const screenOverflow = await wikiScreen(page)
      .locator('> div')
      .last()
      .evaluate((el) => getComputedStyle(el).overflowY);
    expect(screenOverflow).toBe('auto');

    await page.emulateMedia({ media: 'print' });

    await expectShellChromeHidden(page);
    expect(await displayOf(page, '[data-testid="page-tree-panel"]')).toEqual(['none']);
    expect(await displayOf(page, '[data-outline-columns]')).toEqual(['block']);

    // Embedded view scroll container unlocks completely in print.
    const embeddedAfter = await embeddedScroll.evaluate((el) => {
      const thead = el.querySelector('thead');
      return {
        overflowY: getComputedStyle(el).overflowY,
        maxHeight: getComputedStyle(el).maxHeight,
        theadDisplay: thead ? getComputedStyle(thead).display : '',
      };
    });
    expect(embeddedAfter).toEqual({
      overflowY: 'visible',
      maxHeight: 'none',
      theadDisplay: 'table-header-group',
    });

    // Mermaid re-renders natively with light-paper tokens (dark ink text on white paper).
    await expect(diagram).not.toHaveAttribute('data-diagram-dark');
    await expect
      .poll(async () => {
        const lumas = await svgTextLuminances(page, '.doc-diagram[data-state="drawn"] svg text');
        return lumas.length > 0 && lumas.every((luma) => luma < 80);
      })
      .toBe(true);

    await expectPaperColorsAndBreaks(page, endLine);
  });

  test('prints a scheduled course unit preserving schedule summary while hiding interactive buttons', async ({
    page,
  }) => {
    await startInDarkMode(page);
    await openApp(page);
    await expectDarkOnScreen(page);

    const marker = 'PRINT-END-COURSE-SENTINEL';
    const target = await page.evaluate(
      async ({ wsId, body }) => {
        const { backend } = (window as unknown as { fvociDev: PrintDev }).fvociDev;
        const course = await backend.course.createCourse(wsId, {
          title: 'Systems Course',
          visibility: 'open',
        });
        const unit = await backend.course.createUnit(course.id, {
          title: 'Unit 1: Memory Hierarchy',
          kind: 'unit',
          amount: 30,
          amountUnit: 'minutes',
          scheduledDate: '2026-12-05',
        });
        await backend.course.patchUnit(course.id, unit.id, { body, readAt: unit.updatedAt });
        return { courseId: course.id, unitId: unit.id };
      },
      { wsId: WORKSPACE, body: richLongBody(marker) },
    );

    await goInside(page, `/w/${WORKSPACE}/courses/${target.courseId}/${target.unitId}`);
    const courseScreen = page.getByTestId('course-screen');
    await expect(courseScreen).toBeVisible();
    await expect(page.getByTestId('unit-schedule-summary')).toBeVisible();
    await expect(page.getByTestId('unit-complete-toggle')).toBeVisible();
    await expect(page.getByTestId('unit-last-position-add')).toBeVisible();
    const endLine = page.getByText(marker, { exact: true });
    await expect(endLine).toBeAttached();

    const screenOverflow = await courseScreen
      .locator('> div')
      .last()
      .evaluate((el) => getComputedStyle(el).overflowY);
    expect(screenOverflow).toBe('auto');

    await page.emulateMedia({ media: 'print' });

    await expectShellChromeHidden(page);
    expect(await displayOf(page, '[data-testid="unit-tree-panel"]')).toEqual(['none']);
    expect(await displayOf(page, '[data-testid="unit-complete-toggle"]')).toEqual(['none']);
    expect(await displayOf(page, '[data-testid="unit-last-position-add"]')).toEqual(['none']);
    const scheduleSummary = await page.getByTestId('unit-schedule-summary').evaluate((el) => ({
      display: getComputedStyle(el).display,
      text: el.textContent,
    }));
    expect(scheduleSummary.display).not.toBe('none');
    expect(scheduleSummary.text).toContain('30');
    expect(scheduleSummary.text).toContain('2026-12-05');

    await expectPaperColorsAndBreaks(page, endLine);
  });

  test('unlocks board views (Kanban and Table), hides board toolbars, and hides non-card modals', async ({
    page,
  }) => {
    await startInDarkMode(page);
    await openApp(page);
    await expectDarkOnScreen(page);

    const viewIds = await page.evaluate(async (wsId) => {
      const { backend } = (window as unknown as { fvociDev: PrintDev }).fvociDev;
      const boards = await backend.boards(wsId);
      const board = boards.find((item) => item.title === 'Project schedule');
      if (!board) throw new Error('missing Project schedule board');
      const views = await backend.views(board.id);
      const kanban = views.find((item) => item.fields.viewType === 'board');
      const table = views.find((item) => item.fields.viewType === 'table');
      if (!kanban || !table) throw new Error('missing kanban or table view');
      return { boardId: board.id, kanbanId: kanban.id, tableId: table.id };
    }, WORKSPACE);

    await goInside(page, boardPath(viewIds.boardId, viewIds.kanbanId));
    await expect(page.getByTestId('kanban-board')).toBeVisible();

    // Open a non-card modal (Settings) and confirm print hides the modal while keeping `#app` visible.
    if (await strip(page).isVisible()) {
      await strip(page).getByTestId('strip-open-settings').click();
    } else {
      await showSidebar(page);
      await sidebar(page).getByTestId('open-settings').click();
    }
    await expect(page.getByTestId('settings-dialog')).toBeVisible();

    await page.emulateMedia({ media: 'print' });

    await expectShellChromeHidden(page);
    const modalCheck = await page.evaluate(() => {
      const app = document.getElementById('app');
      const settings = document.querySelector<HTMLElement>('[data-testid="settings-dialog"]');
      const overlay = document.querySelector<HTMLElement>('[data-slot="dialog-overlay"]');
      return {
        appDisplay: app ? getComputedStyle(app).display : '',
        settingsDisplay: settings ? getComputedStyle(settings).display : '',
        overlayDisplay: overlay ? getComputedStyle(overlay).display : '',
      };
    });
    expect(modalCheck).toEqual({
      appDisplay: 'block',
      settingsDisplay: 'none',
      overlayDisplay: 'none',
    });

    // Kanban board toolbars hide and columns unlock & wrap onto paper.
    expect(await displayOf(page, '[data-testid="view-header"]')).toEqual(['none']);
    expect(await displayOf(page, '[data-testid="quick-filters"]')).toEqual(['none']);
    const kanbanCheck = await page.evaluate(() => {
      const kanban = document.querySelector<HTMLElement>('[data-testid="kanban"]');
      const board = document.querySelector<HTMLElement>('[data-testid="kanban-board"]');
      const col = document.querySelector<HTMLElement>('[data-column]');
      const cards = document.querySelector<HTMLElement>('[data-column-cards]');
      if (!kanban || !board || !col || !cards) throw new Error('missing kanban nodes');
      return {
        kanbanOverflowY: getComputedStyle(kanban).overflowY,
        boardOverflowX: getComputedStyle(board).overflowX,
        boardOverflowY: getComputedStyle(board).overflowY,
        boardFlexWrap: getComputedStyle(board).flexWrap,
        colMaxHeight: getComputedStyle(col).maxHeight,
        cardsOverflowY: getComputedStyle(cards).overflowY,
      };
    });
    expect(kanbanCheck).toEqual({
      kanbanOverflowY: 'visible',
      boardOverflowX: 'visible',
      boardOverflowY: 'visible',
      boardFlexWrap: 'wrap',
      colMaxHeight: 'none',
      cardsOverflowY: 'visible',
    });

    // Switch back to screen, close Settings, and verify Table view unlocks without breaking grid headers.
    await page.emulateMedia({ media: 'screen' });
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('settings-dialog')).toHaveCount(0);

    await goInside(page, boardPath(viewIds.boardId, viewIds.tableId));
    await expect(page.getByTestId('table')).toBeVisible();

    await page.emulateMedia({ media: 'print' });

    expect(await displayOf(page, '[data-testid="view-header"]')).toEqual(['none']);
    const tableCheck = await page.evaluate(() => {
      const tableView = document.querySelector<HTMLElement>('[data-testid="table-view"]');
      const table = document.querySelector<HTMLElement>('[data-testid="table"]');
      const header = document.querySelector<HTMLElement>(
        '[data-testid="table"] [data-row="header"]',
      );
      const sticky = document.querySelector<HTMLElement>(
        '[data-testid="table"] [data-sticky="top"]',
      );
      if (!tableView || !table || !header || !sticky) throw new Error('missing table nodes');
      return {
        viewOverflowY: getComputedStyle(tableView).overflowY,
        tableOverflowY: getComputedStyle(table).overflowY,
        tableMaxHeight: getComputedStyle(table).maxHeight,
        headerDisplay: getComputedStyle(header).display,
        stickyPosition: getComputedStyle(sticky).position,
      };
    });
    expect(tableCheck).toEqual({
      viewOverflowY: 'visible',
      tableOverflowY: 'visible',
      tableMaxHeight: 'none',
      headerDisplay: 'grid',
      stickyPosition: 'static',
    });
  });

  test('prints only the open card dialog in dark mode with real select option-chip exact color adjust', async ({
    page,
  }) => {
    await startInDarkMode(page);
    await openApp(page);
    await expectDarkOnScreen(page);

    const marker = 'PRINT-END-CARD-SENTINEL';
    const ids = await page.evaluate(
      async ({ wsId, body }) => {
        const { backend } = (window as unknown as { fvociDev: PrintDev }).fvociDev;
        const boards = await backend.boards(wsId);
        const board = boards.find((item) => item.title === 'Project schedule');
        if (!board) throw new Error('missing Project schedule board');
        const [view] = await backend.views(board.id);
        if (!view) throw new Error('missing board view');
        const statusProp = board.cardProperties.find(
          (prop) => prop.type === 'select' && prop.options.length > 0,
        );
        if (!statusProp?.options[0]) throw new Error('missing select property option');
        const card = await backend.createCard(board.id, {
          title: 'Printable Specification Card',
          body,
          properties: { [statusProp.id]: statusProp.options[0].id },
        });
        return { boardId: board.id, viewId: view.id, cardId: card.id };
      },
      { wsId: WORKSPACE, body: richLongBody(marker) },
    );

    await goInside(page, boardPath(ids.boardId, ids.viewId, ids.cardId));
    const dialog = page.getByTestId('card-dialog');
    await expect(dialog).toBeVisible();
    await expect(dialog.locator('[data-slot="option-chip"]').first()).toBeVisible();
    const endLine = dialog.getByText(marker, { exact: true });
    await expect(endLine).toBeAttached();

    const screenScroll = await page
      .getByTestId('card-scroll')
      .evaluate((el) => getComputedStyle(el).overflowY);
    expect(screenScroll).toBe('auto');

    await page.emulateMedia({ media: 'print' });

    await expectShellChromeHidden(page);
    const isolation = await page.evaluate(() => {
      const app = document.getElementById('app');
      const cardDialog = document.querySelector<HTMLElement>('[data-testid="card-dialog"]');
      const overlay = document.querySelector<HTMLElement>('[data-slot="dialog-overlay"]');
      const closeBtn = document.querySelector<HTMLElement>('[data-testid="card-close"]');
      const propRow = cardDialog?.querySelector<HTMLElement>('[data-property]') ?? null;
      const chip = cardDialog?.querySelector<HTMLElement>('[data-slot="option-chip"]') ?? null;
      const cardStyle = cardDialog ? getComputedStyle(cardDialog) : null;
      const propStyle = propRow ? getComputedStyle(propRow) : null;
      const chipStyle = chip ? getComputedStyle(chip) : null;
      return {
        appDisplay: app ? getComputedStyle(app).display : '',
        overlayDisplay: overlay ? getComputedStyle(overlay).display : 'none',
        closeDisplay: closeBtn ? getComputedStyle(closeBtn).display : 'none',
        dialogDisplay: cardStyle?.display ?? '',
        dialogPosition: cardStyle?.position ?? '',
        dialogBg: cardStyle?.backgroundColor ?? '',
        dialogColor: cardStyle?.color ?? '',
        propBreakInside:
          propStyle?.getPropertyValue('break-inside').trim() ||
          propStyle?.getPropertyValue('page-break-inside').trim() ||
          '',
        hasChip: chip !== null,
        chipPrintAdjust:
          chipStyle?.getPropertyValue('print-color-adjust').trim() ||
          chipStyle?.getPropertyValue('-webkit-print-color-adjust').trim() ||
          '',
      };
    });
    expect(isolation).toEqual({
      appDisplay: 'none',
      overlayDisplay: 'none',
      closeDisplay: 'none',
      dialogDisplay: 'block',
      dialogPosition: 'static',
      dialogBg: 'rgb(255, 255, 255)',
      dialogColor: 'rgb(17, 17, 17)',
      propBreakInside: 'avoid',
      hasChip: true,
      chipPrintAdjust: 'exact',
    });
    await expectPaperColorsAndBreaks(page, endLine);
  });

  test('prints a diary page keeping saved moods visible and expanding folded past-year entries', async ({
    page,
  }) => {
    await startInDarkMode(page);
    await openDiary(page, MORNING);
    await expectDarkOnScreen(page);

    const todayMarker = 'PRINT-END-DIARY-TODAY';
    const pastMarker = 'PRINT-END-DIARY-PAST-YEAR';
    const { diaryId } = await page.evaluate(() => {
      const match = /\/diaries\/([0-9a-f-]{36})\//u.exec(window.location.pathname);
      return { diaryId: match?.[1] ?? '' };
    });

    await page.evaluate(
      async ({ id, todayBody, pastBody }) => {
        const { backend } = (window as unknown as { fvociDev: PrintDev }).fvociDev;
        const todayEntry = await backend.diary.createEntry(id, '2026-11-21');
        await backend.diary.patchEntry(id, todayEntry.id, {
          body: todayBody,
          readAt: todayEntry.updatedAt,
          mood: 'great',
          weather: 'Clear sky',
        });
        const pastEntry = await backend.diary.createEntry(id, '2025-11-21');
        await backend.diary.patchEntry(id, pastEntry.id, {
          body: pastBody,
          readAt: pastEntry.updatedAt,
          mood: 'good',
        });
      },
      {
        id: diaryId,
        todayBody: richLongBody(todayMarker),
        pastBody: richLongBody(pastMarker),
      },
    );

    const endToday = diaryPage(page).getByText(todayMarker, { exact: true });
    const endPast = year(page, '2025-11-21').getByText(pastMarker, { exact: true });
    await expect(endToday).toBeAttached();
    await expect(endPast).toBeAttached();
    await expect(diaryPage(page).getByTestId('mood-name')).toBeVisible();
    await expect(year(page, '2025-11-21').getByTestId('mood-shown')).toBeVisible();

    const previewBefore = await year(page, '2025-11-21')
      .getByTestId('entry-preview')
      .evaluate((el) => ({
        overflowY: getComputedStyle(el).overflowY,
        maxHeight: getComputedStyle(el).maxHeight,
      }));
    expect(previewBefore.overflowY).toBe('hidden');
    expect(previewBefore.maxHeight).not.toBe('none');

    await page.emulateMedia({ media: 'print' });

    await expectShellChromeHidden(page);
    for (const navId of ['diary-previous', 'diary-today', 'diary-next', 'diary-pick']) {
      expect(await displayOf(page, `[data-testid="${navId}"]`)).toEqual(['none']);
    }

    // Active entry keeps chosen mood button & mood-name visible while hiding unchosen mood buttons.
    const moodChecks = await diaryPage(page).evaluate((root) => {
      const chosen = root.querySelector<HTMLElement>('[data-testid="mood-great"]');
      const name = root.querySelector<HTMLElement>('[data-testid="mood-name"]');
      const unchosen = Array.from(
        root.querySelectorAll<HTMLElement>('button[data-testid^="mood-"][aria-pressed="false"]'),
      );
      return {
        chosenDisplay: chosen ? getComputedStyle(chosen).display : 'none',
        nameDisplay: name ? getComputedStyle(name).display : 'none',
        unchosenCount: unchosen.length,
        unchosenAllHidden: unchosen.every((el) => getComputedStyle(el).display === 'none'),
      };
    });
    expect(moodChecks.chosenDisplay).not.toBe('none');
    expect(moodChecks.nameDisplay).not.toBe('none');
    expect(moodChecks.unchosenCount).toBe(4);
    expect(moodChecks.unchosenAllHidden).toBe(true);

    // Past-year entry keeps saved mood-shown visible, expands preview, and allows multi-page breaks.
    const diaryChecks = await year(page, '2025-11-21').evaluate((cell) => {
      const cellStyle = getComputedStyle(cell);
      const preview = cell.querySelector<HTMLElement>('[data-testid="entry-preview"]');
      const previewStyle = preview ? getComputedStyle(preview) : null;
      const shownMood = cell.querySelector<HTMLElement>('[data-testid="mood-shown"]');
      return {
        yearBreakInside:
          cellStyle.getPropertyValue('break-inside').trim() ||
          cellStyle.getPropertyValue('page-break-inside').trim(),
        previewOverflowY: previewStyle?.overflowY ?? '',
        previewMaxHeight: previewStyle?.maxHeight ?? '',
        moodShownDisplay: shownMood ? getComputedStyle(shownMood).display : 'none',
      };
    });
    expect(diaryChecks.yearBreakInside).not.toBe('avoid');
    expect(diaryChecks.previewOverflowY).toBe('visible');
    expect(diaryChecks.previewMaxHeight).toBe('none');
    expect(diaryChecks.moodShownDisplay).not.toBe('none');

    await expectPaperColorsAndBreaks(page, endToday);
    await expectPaperColorsAndBreaks(page, endPast);
  });
});
