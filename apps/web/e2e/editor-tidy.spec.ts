/**
 * Code block and whole-document tidying end to end, on the in-memory backend:
 * - lazy loading: neither the tidy worker nor `tidy-wasm-*.wasm` is requested
 *   until the user first clicks Format or invokes Tidy, with zero CSP refusals;
 * - individual code block `[Format]` on JSON and TypeScript, already-formatted
 *   idempotency, and single-step Undo;
 * - syntax error code block preserves original source and reports `Syntax error (L:C)`;
 * - unsupported languages (`python`, `rust`) hide the Format button;
 * - whole-document tidy via `/tidy` slash command and `Mod-Alt-F` cleans
 *   trailing whitespace, collapses 3+ empty paragraphs to 1, formats supported
 *   code blocks, skips broken/unsupported blocks with status count, and undoes
 *   atomically in one step;
 * - read-only cards hide Format buttons and ignore tidy shortcuts.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { openCardWithBody } from './embeds.support.ts';
import { lineBoundary, primaryKey } from './keyboard.support.ts';
import { slash } from './tables.support.ts';

test.describe.configure({ timeout: 90_000 });

const blockAt = (body: Locator, index: number): Locator => body.locator('.doc-code').nth(index);

function cspRefusals(page: Page): string[] {
  const seen: string[] = [];
  page.on('console', (message) => {
    if (message.text().includes('Content Security Policy')) seen.push(message.text());
  });
  return seen;
}

test('loads tidy worker + WASM lazily on first Format click, formats JSON & TS, reports unchanged, and undoes in 1 step', async ({
  page,
}) => {
  const seenCsp = cspRefusals(page);
  const requests: string[] = [];
  const workers: string[] = [];
  page.on('request', (request) => requests.push(new URL(request.url()).pathname));
  page.on('worker', (worker) => workers.push(worker.url()));

  const messyJson =
    '{"alpha":1,"beta":2,"gamma":3,"delta":4,"epsilon":5,"zeta":6,"eta":7,"theta":8}';
  const expectedJson = [
    '{',
    '  "alpha": 1,',
    '  "beta": 2,',
    '  "gamma": 3,',
    '  "delta": 4,',
    '  "epsilon": 5,',
    '  "zeta": 6,',
    '  "eta": 7,',
    '  "theta": 8',
    '}',
  ].join('\n');
  const messyTs = 'export const   greet=(name:string):string=>{return`hi ${name}`}';
  const expectedTs = 'export const greet = (name: string): string => {\n  return `hi ${name}`;\n};';

  const body = await openCardWithBody(page, 'Getting started', {
    type: 'doc',
    content: [
      { type: 'paragraph', content: [{ type: 'text', text: 'Code formatting check' }] },
      {
        type: 'codeBlock',
        attrs: { language: 'json' },
        content: [{ type: 'text', text: messyJson }],
      },
      { type: 'codeBlock', attrs: { language: 'ts' }, content: [{ type: 'text', text: messyTs }] },
    ],
  });
  await expect(body).toHaveAttribute('data-editor', 'ready');
  await expect(body.locator('p').first()).toHaveText('Code formatting check');

  // Invariant: before clicking Format, neither the tidy worker nor tidy WASM has been fetched.
  expect(requests.filter((path) => /code-tidy|tidy-wasm/.test(path))).toEqual([]);
  expect(workers.filter((url) => url.includes('code-tidy-worker'))).toEqual([]);

  const jsonBlock = blockAt(body, 0);
  const tsBlock = blockAt(body, 1);
  const jsonTidy = jsonBlock.locator('button.doc-code-tidy');
  const tsTidy = tsBlock.locator('button.doc-code-tidy');
  await expect(jsonTidy).toBeVisible();
  await expect(jsonTidy).toHaveAccessibleName(/Format code|코드 정돈/);
  await expect(tsTidy).toBeVisible();

  // First click: lazily fetches same-origin worker + capped WASM and formats JSON.
  await jsonTidy.click();
  await expect(jsonBlock.locator('pre > code')).toHaveJSProperty('textContent', expectedJson, {
    timeout: 30_000,
  });
  await expect(jsonBlock.getByRole('status')).toHaveText(/Formatted code|코드를 정돈했습니다/);
  expect(workers.some((url) => new URL(url).pathname.includes('/code-tidy-worker-'))).toBe(true);
  expect(requests.some((path) => /\/tidy-wasm-[0-9a-f]+\.wasm$/.test(path))).toBe(true);
  expect(workers.every((url) => new URL(url).origin === new URL(page.url()).origin)).toBe(true);

  // Clicking Format a second time reports Already formatted without changing the block.
  await jsonTidy.click();
  await expect(jsonBlock.getByRole('status')).toHaveText(
    /Already formatted|이미 정돈되어 있습니다/,
  );
  await expect(jsonBlock.locator('pre > code')).toHaveJSProperty('textContent', expectedJson);

  // Format TypeScript block and verify single-step Undo restores it.
  await tsTidy.click();
  await expect(tsBlock.locator('pre > code')).toHaveJSProperty('textContent', expectedTs, {
    timeout: 30_000,
  });
  await tsBlock.locator('pre > code').click();
  await page.keyboard.press(await primaryKey(page, 'z'));
  await expect(tsBlock.locator('pre > code')).toHaveJSProperty('textContent', messyTs);

  expect(seenCsp).toEqual([]);
});

test('preserves syntax-error code blocks with line/column status and hides Format on unsupported languages', async ({
  page,
}) => {
  const brokenJson = '{\n  "broken": \n}';
  const body = await openCardWithBody(page, 'Getting started', {
    type: 'doc',
    content: [
      { type: 'paragraph', content: [{ type: 'text', text: 'Syntax error check' }] },
      {
        type: 'codeBlock',
        attrs: { language: 'json' },
        content: [{ type: 'text', text: brokenJson }],
      },
      {
        type: 'codeBlock',
        attrs: { language: 'python' },
        content: [{ type: 'text', text: 'def f(x):\n    return x' }],
      },
    ],
  });
  await expect(body).toHaveAttribute('data-editor', 'ready');
  await expect(body.locator('p').first()).toHaveText('Syntax error check');

  const jsonBlock = blockAt(body, 0);
  const pythonBlock = blockAt(body, 1);

  await expect(pythonBlock.locator('button.doc-code-tidy')).toBeHidden();
  await expect(jsonBlock.locator('button.doc-code-tidy')).toBeVisible();

  await jsonBlock.locator('button.doc-code-tidy').click();
  await expect(jsonBlock.getByRole('status')).toHaveText(/(?:Syntax error|구문 오류) \(\d+:\d+\)/, {
    timeout: 30_000,
  });
  // Original invalid source stays intact (exact indentation and newlines).
  await expect(jsonBlock.locator('pre > code')).toHaveJSProperty('textContent', brokenJson);
});

test('tidies the entire document via /tidy in one undoable step and skips broken/unsupported blocks', async ({
  page,
}) => {
  const brokenJson = '{"bad": }';
  const rustCode = 'fn main() {   let x = 1;   }';

  const body = await openCardWithBody(page, 'Getting started', {
    type: 'doc',
    content: [
      { type: 'paragraph', content: [{ type: 'text', text: 'Trailing spaces   ' }] },
      { type: 'paragraph' },
      { type: 'paragraph' },
      { type: 'paragraph' },
      { type: 'paragraph', content: [{ type: 'text', text: 'After blanks' }] },
      {
        type: 'codeBlock',
        attrs: { language: 'json' },
        content: [{ type: 'text', text: '{"b":2,"a":1}' }],
      },
      {
        type: 'codeBlock',
        attrs: { language: 'json' },
        content: [{ type: 'text', text: brokenJson }],
      },
      {
        type: 'codeBlock',
        attrs: { language: 'rust' },
        content: [{ type: 'text', text: rustCode }],
      },
    ],
  });
  await expect(body).toHaveAttribute('data-editor', 'ready');
  await expect(body.locator('p').first()).toHaveJSProperty('textContent', 'Trailing spaces   ');

  // Invoke `/tidy` from the slash menu at the end of the "After blanks" paragraph.
  const targetParagraph = body.locator('p', { hasText: 'After blanks' });
  await targetParagraph.click();
  await lineBoundary(page, 'end');
  await page.keyboard.type(' ');
  await slash(page, 'tidy', 'Tidy document');

  // Wait for tidy status and check every transformation applied cleanly.
  const status = body.locator('.doc-editor-status');
  await expect(status).toHaveText(
    /Document tidied \(1 code block\(s\) skipped\)|본문을 정돈했습니다 \(코드 블록 1개 건너뜀\)/,
    { timeout: 30_000 },
  );
  await expect(body.locator('p').first()).toHaveJSProperty('textContent', 'Trailing spaces');
  await expect(blockAt(body, 0).locator('pre > code')).toHaveJSProperty(
    'textContent',
    '{ "b": 2, "a": 1 }',
  );
  await expect(blockAt(body, 1).locator('pre > code')).toHaveJSProperty('textContent', brokenJson);
  await expect(blockAt(body, 2).locator('pre > code')).toHaveJSProperty('textContent', rustCode);

  // 3 consecutive empty paragraphs between "Trailing spaces" and "After blanks" collapsed to 1.
  const paragraphCountAfter = await body.locator('.ProseMirror > p').count();
  expect(paragraphCountAfter).toBe(3);

  // One single Undo restores the tidied code block and collapsed empty paragraphs together.
  await page.keyboard.press(await primaryKey(page, 'z'));
  await expect(blockAt(body, 0).locator('pre > code')).toHaveJSProperty(
    'textContent',
    '{"b":2,"a":1}',
  );
  expect(await body.locator('.ProseMirror > p').count()).toBe(5);
});

test('hides Format buttons and refuses Mod-Alt-F on a read-only card', async ({ page }) => {
  const messyJson = '{"a":1,"b":2}';
  const body = await openCardWithBody(page, 'Study notes', {
    type: 'doc',
    content: [
      { type: 'paragraph', content: [{ type: 'text', text: 'Read-only   ' }] },
      {
        type: 'codeBlock',
        attrs: { language: 'json' },
        content: [{ type: 'text', text: messyJson }],
      },
    ],
  });
  await expect(body).toHaveAttribute('data-editor', 'reading');
  await expect(blockAt(body, 0).locator('pre > code')).toHaveJSProperty('textContent', messyJson);
  await expect(blockAt(body, 0).locator('button.doc-code-tidy')).toBeHidden();

  await body.click();
  await page.keyboard.press(await primaryKey(page, 'Alt+f'));
  await expect(blockAt(body, 0).locator('pre > code')).toHaveJSProperty('textContent', messyJson);
  await expect(body.locator('p').first()).toHaveJSProperty('textContent', 'Read-only   ');
});
