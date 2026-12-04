/**
 * The filing comparison studio, on the backend in memory: opened from a
 * page's slash menu (`/공시`, `/dart`); the DART sample compared, its
 * changes listed first with the renumbered note's move, filtered, searched,
 * and a pair's redline opened side by side and unified; the summary put
 * into the page as a heading, a table and callouts; the report saved as
 * Markdown, Word and Hangul; two years read from files the reader chose;
 * a summary too large for the body's room refused before it goes in; a
 * card's body, which takes the 10-K sample's summary as a page's does. On a
 * phone (390 × 844) every field is at least 16 px, every control at least
 * 44 px where the pointer is coarse, and nothing is wider than the screen
 * nor cut off; on a desktop (1280 × 800) the redline shows side by side.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { openApp } from './shell.support.ts';
import { slash } from './tables.support.ts';
import { editor, openTaskCard } from './versions.support.ts';
import { nameThePage, newWiki, pageBody } from './wiki.support.ts';

test.describe.configure({ mode: 'parallel', timeout: 90_000 });

const PHONE = { width: 390, height: 844 };
const DESKTOP = { width: 1280, height: 800 };
const LABEL = 'Compare filings (DART · 10-K)';

const studio = (page: Page): Locator => page.getByTestId('filing-studio');

/** A new wiki's first page, named, its body ready to be written. */
async function newPage(page: Page): Promise<Locator> {
  await openApp(page);
  await newWiki(page, 'Audit');
  await page.getByTestId('wiki-first-page').click();
  await nameThePage(page, 'FY 2026 review');
  await expect(page.getByTestId('page-body')).toHaveAttribute('data-editor', 'ready');
  return pageBody(page);
}

/** Opens the studio from the body's slash menu, typing `word`, on an empty last line. */
async function openStudio(page: Page, body: Locator, word: string): Promise<void> {
  await body.click();
  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.press('Enter');
  await slash(page, word, LABEL);
  await expect(studio(page)).toBeVisible();
}

/** The fields of the studio whose text is smaller than 16 px. */
const smallFields = (page: Page): Promise<string[]> =>
  studio(page).evaluate((root) =>
    [...root.querySelectorAll('input, select, textarea')].flatMap((field) => {
      const size = Number.parseFloat(getComputedStyle(field).fontSize);
      return size < 16 ? [`${field.outerHTML.slice(0, 80)}: ${String(size)}px`] : [];
    }),
  );

/**
 * Waits until nothing in the studio is moving: the dialog opens growing from
 * 95 %, and a box measured while it grows is that much smaller.
 */
const settled = (page: Page): Promise<unknown> =>
  studio(page).evaluate((root) =>
    Promise.all(root.getAnimations({ subtree: true }).map((animation) => animation.finished)),
  );

/** The controls of the studio lower than 44 px, where the pointer is coarse; none where it is fine. */
const smallTargets = async (page: Page): Promise<string[]> => {
  await settled(page);
  return studio(page).evaluate((root) => {
    if (!matchMedia('(pointer: coarse)').matches) return [];
    return [...root.querySelectorAll('button, input, textarea, [role="tab"]')].flatMap(
      (control) => {
        const box = control.getBoundingClientRect();
        if (box.width === 0) return [];
        return box.height < 43.5
          ? [`${control.outerHTML.slice(0, 80)}: ${String(box.height)}px`]
          : [];
      },
    );
  });
};

/**
 * What is wider than it may be: the page or the studio wider than the
 * screen, or a box of the studio that cuts off what it holds sideways, hiding
 * it where no scrolling reaches. A box that scrolls sideways, as the figures
 * do, is none; nor is text cut short with an ellipsis, a field, or text for a
 * screen reader alone.
 */
const tooWide = async (page: Page): Promise<string[]> => {
  await settled(page);
  return studio(page).evaluate((dialog) => {
    const problems: string[] = [];
    const root = document.documentElement;
    if (root.scrollWidth > innerWidth) problems.push(`page: ${String(root.scrollWidth)}`);
    const box = dialog.getBoundingClientRect();
    if (box.left < 0 || box.right > innerWidth + 0.5) problems.push(`studio: ${String(box.right)}`);
    for (const element of [dialog, ...dialog.querySelectorAll('*')]) {
      if (element.matches('input, textarea, select, .sr-only') || element.clientWidth <= 1)
        continue;
      const style = getComputedStyle(element);
      if (!['hidden', 'clip'].includes(style.overflowX) || style.textOverflow === 'ellipsis')
        continue;
      if (element.scrollWidth > element.clientWidth + 1) {
        const sizes = `${String(element.scrollWidth)} > ${String(element.clientWidth)}`;
        problems.push(`${element.outerHTML.slice(0, 80)}: ${sizes}`);
      }
    }
    return problems;
  });
};

/** The bytes of a download. */
async function bytesOf(
  page: Page,
  click: () => Promise<void>,
): Promise<{ name: string; bytes: Buffer }> {
  const saved = page.waitForEvent('download');
  await click();
  const download = await saved;
  const chunks: Buffer[] = [];
  for await (const chunk of await download.createReadStream()) chunks.push(chunk as Buffer);
  return { name: download.suggestedFilename(), bytes: Buffer.concat(chunks) };
}

for (const [name, size, word] of [
  ['phone', PHONE, '공시'],
  ['desktop', DESKTOP, 'dart'],
] as const) {
  test(`the DART sample is compared, its redline opened, its summary put in and saved (${name})`, async ({
    page,
  }) => {
    await page.setViewportSize(size);
    const body = await newPage(page);
    await openStudio(page, body, word);
    if (name === 'phone') expect(await smallFields(page)).toEqual([]);
    expect(await smallTargets(page)).toEqual([]);
    expect(await tooWide(page)).toEqual([]);

    await page.getByTestId('filing-sample-dart').click();
    await expect(page.getByTestId('filing-summary')).toHaveText(
      '제55기 → 제56기: 17 sections compared',
    );
    await expect(page.getByTestId('filing-radar')).toContainText('Going concern');
    await expect(page.getByTestId('filing-pair')).toHaveCount(11);
    await studio(page).getByRole('button', { name: 'All (17)' }).click();
    await expect(page.getByTestId('filing-pair')).toHaveCount(17);
    await page.getByTestId('filing-search').fill('특수관계자');
    const related = page.getByTestId('filing-pair').filter({ hasText: '15. 특수관계자 거래' });
    await expect(related.getByTestId('filing-shift')).toHaveText('주석 14 → 15');
    await related.getByRole('button').first().click();
    const prior = page.getByTestId('filing-redline-prior');
    const current = page.getByTestId('filing-redline-current');
    await expect(prior.locator('del').first()).toBeVisible();
    await expect(current.locator('ins').first()).toBeVisible();
    const [left, right] = await Promise.all([prior.boundingBox(), current.boundingBox()]);
    // Side by side on a desktop, one under the other on a phone.
    if (name === 'desktop') expect(right?.x ?? 0).toBeGreaterThan((left?.x ?? 0) + 100);
    else expect(right?.y ?? 0).toBeGreaterThan(left?.y ?? 0);
    await expect(page.getByTestId('filing-figures').locator('tbody tr').first()).toBeVisible();
    if (name === 'phone') expect(await smallFields(page)).toEqual([]);
    expect(await smallTargets(page)).toEqual([]);
    expect(await tooWide(page)).toEqual([]);
    await studio(page).getByRole('button', { name: 'Unified' }).click();
    await expect(page.getByTestId('filing-redline-unified').locator('ins').first()).toBeVisible();
    expect(await tooWide(page)).toEqual([]);

    for (const [label, extension] of [
      ['Markdown (.md)', '.md'],
      ['Word (.docx)', '.docx'],
      ['Hangul (.hwpx)', '.hwpx'],
    ] as const) {
      const file = await bytesOf(page, () =>
        studio(page).getByRole('button', { name: label }).click(),
      );
      // WebKit saves the spaces of a name as underscores.
      expect(file.name.replaceAll('_', ' ')).toBe(`Filing comparison  제55기 → 제56기${extension}`);
      if (extension === '.md')
        expect(file.bytes.toString('utf8')).toContain('# Filing comparison: 제55기 → 제56기');
      else expect(file.bytes.subarray(0, 2).toString('latin1')).toBe('PK');
    }

    await studio(page).getByRole('button', { name: 'Insert into body' }).click();
    await expect(page.getByTestId('filing-status')).toHaveText('Put into the body.');
    await page.keyboard.press('Escape');
    await expect(studio(page)).toHaveCount(0);
    await expect(body.locator('h2')).toHaveText('Filing comparison: 제55기 → 제56기');
    await expect(body.locator('table')).toHaveCount(2);
    await expect(body.locator('table').first()).toContainText('주석 14 → 15');
    await expect(body.locator('[data-callout]').first()).toBeVisible();
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    ).toBe(true);
  });
}

test('two years read from files are compared, and a summary too large for the body is refused', async ({
  page,
}) => {
  await page.setViewportSize(DESKTOP);
  const body = await newPage(page);
  await openStudio(page, body, '10-k');

  const filing = (year: number): string =>
    [
      '<html><body><h2>Item 1A. Risk Factors</h2>',
      `<p>In ${String(year)} we faced supply risks.</p>`,
      '<h2>Notes to Consolidated Financial Statements</h2>',
      '<h3>Note 11 — Contingencies</h3>',
      year === 2025
        ? '<p>We are not a party to any material litigation.</p>'
        : '<p>We are a defendant in a patent lawsuit seeking damages.</p>',
      '</body></html>',
    ].join('');
  await page.getByTestId('filing-prior-file').setInputFiles({
    name: 'example-10k-FY2025.html',
    mimeType: 'text/html',
    buffer: Buffer.from(filing(2025)),
  });
  await page.getByTestId('filing-current-file').setInputFiles({
    name: 'example-10k-FY2026.html',
    mimeType: 'text/html',
    buffer: Buffer.from(filing(2026)),
  });
  await expect(page.getByTestId('filing-prior-read')).toContainText('example-10k-FY2025.html');
  await expect(page.getByTestId('filing-current-period')).toHaveValue('FY2026');
  await page.getByTestId('filing-compare').click();
  await expect(page.getByTestId('filing-summary')).toHaveText(
    'FY2025 → FY2026: 3 sections compared',
  );
  await expect(page.getByTestId('filing-radar')).toContainText('Contingencies and litigation');

  // Two years of 260 notes with long titles: a summary past what the room takes at once.
  const title = '특수관계자와의 거래 및 지급보증과 담보제공 자산의 내역'.repeat(2);
  const year = (value: number) =>
    Array.from(
      { length: 260 },
      (_, at) =>
        `주석 ${String(at + 1)}. ${title} ${String(at + 1)}호\n${String(value)}년 말 잔액은 ${String((at + 1) * value)}백만원입니다.`,
    ).join('\n');
  await studio(page).getByRole('tab', { name: 'Filings' }).click();
  await page.getByTestId('filing-prior-paste').fill(year(2025));
  await page.getByTestId('filing-current-paste').fill(year(2026));
  await page.getByTestId('filing-compare').click();
  await expect(page.getByTestId('filing-summary')).toContainText('260 sections compared');
  await studio(page).getByRole('button', { name: 'Insert into body' }).click();
  await expect(page.getByTestId('filing-status')).toHaveText(
    'The summary is too large to put into a shared body at once (64 KB). Download it as a file instead.',
  );
  await page.getByTestId('filing-close').click();
  await expect(studio(page)).toHaveCount(0);
  await expect(body.locator('table')).toHaveCount(0);
  await expect(page.getByText('was too large to send')).toHaveCount(0);
});

test("a card's body opens the studio too, and takes the 10-K sample's summary", async ({
  page,
}) => {
  await page.setViewportSize(PHONE);
  await openTaskCard(page);
  const body = editor(page);
  await openStudio(page, body, '감사');
  await page.getByTestId('filing-sample-sec').click();
  await expect(page.getByTestId('filing-summary')).toHaveText(
    'FY 2025 → FY 2026: 18 sections compared',
  );
  expect(await tooWide(page)).toEqual([]);
  await studio(page).getByRole('button', { name: 'Insert into body' }).click();
  await expect(page.getByTestId('filing-status')).toHaveText('Put into the body.');
  await page.getByTestId('filing-close').click();
  await expect(studio(page)).toHaveCount(0);
  await expect(page.getByTestId('card-dialog')).toBeVisible();
  await expect(body.locator('h2').last()).toHaveText('Filing comparison: FY 2025 → FY 2026');
  await expect(body.locator('table').first()).toContainText('Note 11 → 12');
  await expect(body.locator('[data-callout]').first()).toBeVisible();
});
