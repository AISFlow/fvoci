/**
 * An intake form of a board on the real server: its admin makes it in the
 * board's share dialog (questions, one shown by a select's answer and one by
 * a checkbox, consent, a value set unasked, an option drawn at random), a
 * browser signed in as nobody fills it in at 390 pixels (inputs of 16px, as
 * tall as a finger, nothing wider than the page), a missing answer and
 * missing consent are said before anything is sent, the card it sends lands
 * on the open board without a reload with the server's values, a new link
 * leaves the old one opening nothing, and a form naming properties the board
 * no longer has is still saved and turned off. A form whose consent text
 * changes while it is filled in is read again with the answers kept and
 * consent unchecked, and the card it then sends keeps the words agreed to; a
 * choice taken away meanwhile is dropped, its question named, and every other
 * answer kept. Pictures go to `target/screens/intake-forms/` when
 * `FVOCI_SCREENS` is set.
 */
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

import { screensDir } from '../e2e/screens.ts';

import {
  boardPath,
  person,
  register,
  type Schemas,
  signedIn,
  signInOnPage,
  watchErrors,
} from './support.ts';

test.use({ locale: 'en-US' });

interface Board {
  workspaceId: string;
  boardId: string;
  viewId: string;
}

/** A board in the organization people share, with the properties the form asks for. */
async function makeIntakeBoard(api: APIRequestContext): Promise<Board> {
  const workspaces = (await (
    await api.get('/api/v1/users/me/workspaces')
  ).json()) as Schemas['UserWorkspace'][];
  const workspace = workspaces.find((one) => one.kind === 'shared');
  if (!workspace) throw new Error('no shared workspace');
  const option = (id: string, label: string) => ({ id, label, color: 'blue' });
  const made = await api.post(`/api/v1/w/${workspace.id}/boards`, {
    data: {
      visibility: 'private',
      title: 'Support inbox',
      cardProperties: [
        {
          id: 'kind',
          name: 'Kind',
          type: 'select',
          options: [option('bug', 'Bug'), option('idea', 'Idea')],
        },
        { id: 'steps', name: 'Steps', type: 'text', options: [] },
        { id: 'urgent', name: 'Urgent', type: 'checkbox', options: [] },
        { id: 'contact', name: 'Contact', type: 'email', options: [] },
        { id: 'source', name: 'Source', type: 'text', options: [] },
        {
          id: 'cohort',
          name: 'Cohort',
          type: 'select',
          options: [option('ca', 'A'), option('cb', 'B')],
        },
      ],
      firstView: {
        title: 'All',
        viewType: 'board',
        fields: {
          viewType: 'board',
          groupBy: 'kind',
          visibleGroups: ['bug', 'idea', ''],
          hiddenGroups: [],
          collapsedGroups: [],
          sort: [],
          shownProperties: [],
          filter: { operation: 'and', filters: [] },
        },
      },
    },
  });
  expect(made.ok()).toBe(true);
  const board = (await made.json()) as Schemas['Container'];
  const [view] = (await (
    await api.get(`/api/v1/w/${board.workspaceId}/boards/${board.id}/views`)
  ).json()) as Schemas['Block'][];
  return { workspaceId: board.workspaceId, boardId: board.id, viewId: view?.id ?? '' };
}

async function shoot(page: Page, name: string): Promise<void> {
  if (!process.env.FVOCI_SCREENS) return;
  await page.screenshot({
    path: `${screensDir('intake-forms')}/${name}.png`,
    animations: 'disabled',
    fullPage: true,
  });
}

/** Adds the question of `property` in the editor, and gives it what the test asks. */
async function addQuestion(page: Page, property: string): Promise<void> {
  const editor = page.getByTestId('form-editor');
  await editor.getByTestId('form-add-question').selectOption({ label: property });
  await expect(editor.getByTestId('form-question').filter({ hasText: property })).toBeVisible();
}

/** What a phone needs of the form: 16px inputs, targets a finger hits, nothing wider than the page. */
async function fitsAPhone(page: Page): Promise<void> {
  const measured = await page.evaluate(() => {
    const form = document.querySelector('[data-testid="intake-form"]');
    const controls = [
      ...(form?.querySelectorAll<HTMLElement>('input:not([type="checkbox"]), select, textarea') ??
        []),
    ].filter((one) => one.offsetParent !== null);
    const targets = [
      ...(form?.querySelectorAll<HTMLElement>('input, select, button[type="submit"]') ?? []),
    ]
      .filter((one) => one.offsetParent !== null)
      .map((one) => one.closest('label') ?? one);
    return {
      fonts: controls.map((one) => parseFloat(getComputedStyle(one).fontSize)),
      heights: targets.map((one) => one.getBoundingClientRect().height),
      overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    };
  });
  expect(measured.fonts.length).toBeGreaterThan(0);
  for (const size of measured.fonts) expect(size).toBeGreaterThanOrEqual(16);
  for (const height of measured.heights) expect(height).toBeGreaterThanOrEqual(44);
  expect(measured.overflow).toBeLessThanOrEqual(0);
}

test('a form made in the share dialog takes a card from anyone with its link, until the link changes', async ({
  browser,
  baseURL,
}) => {
  const base = baseURL ?? '';
  const owner = person('intake');
  await register(base, owner);
  const api = await signedIn(base, owner);
  const board = await makeIntakeBoard(api);

  // The admin makes the form in the board's share dialog.
  const ownerPage = await (await browser.newContext({ locale: 'en-US', baseURL: base })).newPage();
  const ownerErrors = watchErrors(ownerPage);
  await ownerPage.goto(boardPath(board, board.viewId));
  await signInOnPage(ownerPage, owner);
  await ownerPage.getByTestId('share-board').click();
  const share = ownerPage.getByTestId('share-dialog');
  const section = share.getByTestId('board-forms');
  await expect(section.getByText('No forms yet.')).toBeVisible();
  await section.getByTestId('board-forms-new').click();
  const editor = ownerPage.getByTestId('form-editor');
  await expect(editor).toBeVisible();
  await editor.getByTestId('form-editor-title').fill('Report a problem');
  await addQuestion(ownerPage, 'Kind');
  await addQuestion(ownerPage, 'Steps');
  await addQuestion(ownerPage, 'Urgent');
  await addQuestion(ownerPage, 'Contact');
  const questions = editor.getByTestId('form-question');
  await questions
    .nth(1)
    .getByTestId('form-question-show-when')
    .selectOption({ label: 'Kind is Bug' });
  await questions
    .nth(3)
    .getByTestId('form-question-show-when')
    .selectOption({ label: 'Urgent is checked' });
  await questions.nth(3).getByTestId('form-question-required').click();
  await editor.getByTestId('form-add-default').selectOption({ label: 'Source' });
  await editor
    .getByTestId('form-default')
    .getByRole('textbox', { name: 'Source' })
    .fill('web form');
  await editor.getByTestId('form-assign').click();
  await editor.getByTestId('form-editor-consent').click();
  await editor.getByTestId('form-editor-consent-text').fill('You may write back to me.');
  await editor.getByTestId('form-editor-save').click();
  await expect(editor).toHaveCount(0);
  const row = section.getByTestId('board-form');
  await expect(row).toHaveCount(1);
  // Asked, set unasked and drawn are three properties: the draw took the select nobody asks.
  const [made] = (await (
    await api.get(`/api/v1/w/${board.workspaceId}/boards/${board.boardId}/forms`)
  ).json()) as Schemas['BoardForm'][];
  expect(made?.randomAssignment).toMatchObject({ propertyId: 'cohort', optionIds: ['ca', 'cb'] });
  expect(made?.defaultProperties).toEqual({ source: 'web form' });
  await expect(row.getByTestId('board-form-count')).toHaveText('Responses: 0');
  const firstLink = (await row.getByTestId('board-form-link').getAttribute('href')) ?? '';
  expect(firstLink).toMatch(/\/forms\/[^/]+$/);
  const formPath = new URL(firstLink).pathname;
  await ownerPage.keyboard.press('Escape');
  await expect(share).toHaveCount(0);

  // Anyone with the link, signed in as nobody, on a phone.
  const visitor = await browser.newContext({
    locale: 'en-US',
    baseURL: base,
    viewport: { width: 390, height: 844 },
    hasTouch: true,
  });
  const page = await visitor.newPage();
  const errors = watchErrors(page);
  const sent: string[] = [];
  page.on('request', (request) => {
    if (request.url().includes('/submit')) sent.push(request.method());
  });
  await page.goto(formPath);
  const form = page.getByTestId('intake-form');
  await expect(page.getByRole('heading', { name: 'Report a problem' })).toBeVisible();
  await expect(form.getByLabel('Steps')).toHaveCount(0);
  await expect(form.getByLabel('Contact')).toHaveCount(0);
  await fitsAPhone(page);
  await shoot(page, 'form-390');

  // Shown by the answers so far.
  await form.getByLabel('Kind').selectOption({ label: 'Bug' });
  await expect(form.getByLabel('Steps')).toBeVisible();
  await form.getByLabel('Urgent').check();
  await expect(form.getByLabel(/^Contact/)).toBeVisible();
  await fitsAPhone(page);

  // What is missing is said before anything is sent.
  await form.getByTestId('intake-title').fill('The export button does nothing');
  await form.getByTestId('intake-submit').click();
  await expect(page.getByTestId('intake-failure')).toHaveText('Some answers need attention.');
  await expect(form.getByText('This answer is required.')).toBeVisible();
  await expect(form.getByText('Agree to send your response.')).toBeVisible();
  expect(sent).toEqual([]);
  await shoot(page, 'form-390-missing');

  await form.getByLabel('Steps').fill('Open a board, press Export.');
  await form.getByLabel(/^Contact/).fill('reporter@example.test');
  await form.getByTestId('intake-consent').check();
  await form.getByTestId('intake-submit').click();
  await expect(page.getByTestId('intake-thanks')).toContainText(
    'Thank you. Your response was sent.',
  );
  await expect(page.getByTestId('intake-another')).toBeVisible();
  expect(sent).toEqual(['POST']);
  await shoot(page, 'form-390-thanks');

  // The card is on the open board, without a reload, with what the server set.
  await expect(ownerPage.getByText('The export button does nothing')).toBeVisible();
  const cards = (await (
    await api.get(`/api/v1/w/${board.workspaceId}/boards/${board.boardId}/cards`)
  ).json()) as Schemas['Card'][];
  const card = cards.find((one) => one.title === 'The export button does nothing');
  expect(card?.properties).toMatchObject({
    kind: 'bug',
    steps: 'Open a board, press Export.',
    urgent: 'true',
    contact: 'reporter@example.test',
    source: 'web form',
  });
  expect(['ca', 'cb']).toContain(card?.properties.cohort);

  // A new link: the old one opens nothing, the new one the form.
  await ownerPage.getByTestId('share-board').click();
  await expect(row.getByTestId('board-form-count')).toHaveText('Responses: 1');
  await row.getByTestId('board-form-rotate').click();
  const confirm = ownerPage.getByTestId('confirm-dialog');
  await confirm.getByRole('button', { name: 'New link' }).click();
  await expect(row.getByTestId('board-form-link')).not.toHaveAttribute('href', firstLink);
  const secondLink = (await row.getByTestId('board-form-link').getAttribute('href')) ?? '';
  await page.goto(formPath);
  await expect(page.getByTestId('intake-missing')).toBeVisible();
  const visitorApi = visitor.request;
  expect((await visitorApi.get(`/api/v1${formPath}`)).status()).toBe(404);
  const secondPath = new URL(secondLink).pathname;
  await page.goto(secondPath);
  await expect(page.getByRole('heading', { name: 'Report a problem' })).toBeVisible();

  // The property of the value set unasked goes from the board: the editor, opened on the
  // board as it is now, saves the form without it.
  const boardApiPath = `/api/v1/w/${board.workspaceId}/containers/${board.boardId}`;
  const withoutSource = await api.patch(boardApiPath, {
    data: { deletedCardProperties: ['source'] },
  });
  expect(withoutSource.status()).toBe(200);
  await ownerPage.reload();
  await ownerPage.getByTestId('share-board').click();

  // Changed: a new title, and the draw taken away (sent as null).
  const formsPath = `/api/v1/w/${board.workspaceId}/boards/${board.boardId}/forms`;
  await row.getByTestId('board-form-edit').click();
  await expect(editor).toBeVisible();
  await expect(editor.getByTestId('form-editor-title')).toHaveValue('Report a problem');
  await editor.getByTestId('form-editor-title').fill('Report a bug');
  await editor.getByTestId('form-assign').click();
  await editor.getByTestId('form-editor-save').click();
  await expect(editor).toHaveCount(0);
  await expect(row).toContainText('Report a bug');
  const [edited] = (await (await api.get(formsPath)).json()) as Schemas['BoardForm'][];
  expect(edited?.title).toBe('Report a bug');
  expect(edited?.randomAssignment ?? undefined).toBeUndefined();
  expect(edited?.fields).toHaveLength(4);
  expect(edited?.defaultProperties).toEqual({});

  // A question's property goes too: turning the form off is never refused, and keeps it.
  const withoutUrgent = await api.patch(boardApiPath, {
    data: { deletedCardProperties: ['urgent'] },
  });
  expect(withoutUrgent.status()).toBe(200);

  // Turned off, its link opens nothing; the switch shows what the server holds.
  const enabled = row.getByTestId('board-form-enabled');
  await expect(enabled).toHaveAttribute('aria-checked', 'true');
  await enabled.click();
  await expect(enabled).toHaveAttribute('aria-checked', 'false');
  await page.goto(secondPath);
  await expect(page.getByTestId('intake-missing')).toBeVisible();
  const [off] = (await (await api.get(formsPath)).json()) as Schemas['BoardForm'][];
  expect(off?.enabled).toBe(false);
  expect(off?.fields).toHaveLength(4);

  // Deleted, after asking: the row goes, and the form with it; the card stays.
  await row.getByTestId('board-form-delete').click();
  await confirm.getByRole('button', { name: 'Delete' }).click();
  await expect(row).toHaveCount(0);
  await expect(section.getByText('No forms yet.')).toBeVisible();
  expect(await (await api.get(formsPath)).json()).toEqual([]);
  await expect(ownerPage.getByText('The export button does nothing')).toBeVisible();

  expect(errors).toEqual([]);
  expect(ownerErrors).toEqual([]);
  await visitor.close();
  await api.dispose();
});

test('a form that changes while it is filled in says so, keeps the answers, and records the words agreed to', async ({
  browser,
  baseURL,
}) => {
  const base = baseURL ?? '';
  const owner = person('intake-change');
  await register(base, owner);
  const api = await signedIn(base, owner);
  const board = await makeIntakeBoard(api);
  const formsPath = `/api/v1/w/${board.workspaceId}/boards/${board.boardId}/forms`;
  const made = await api.post(formsPath, {
    data: {
      title: 'Report a problem',
      fields: [{ propertyId: 'kind' }, { propertyId: 'steps' }],
      consentRequired: true,
      consentText: 'You may write back to me.',
    },
  });
  expect(made.status()).toBe(201);
  const form = (await made.json()) as Schemas['BoardForm'];
  const formPath = `/forms/${form.token}`;

  const visitor = await browser.newContext({
    locale: 'en-US',
    baseURL: base,
    viewport: { width: 390, height: 844 },
    hasTouch: true,
  });
  const page = await visitor.newPage();
  const errors = watchErrors(page);
  await page.goto(formPath);
  const shown = page.getByTestId('intake-form');
  await expect(shown.getByText('You may write back to me.')).toBeVisible();
  await shown.getByTestId('intake-title').fill('Export does nothing');
  await shown.getByLabel('Kind').selectOption({ label: 'Bug' });
  await shown.getByLabel('Steps').fill('Press Export.');
  await shown.getByTestId('intake-consent').check();

  // The admin changes the words while the visitor fills the form in.
  const changed = await api.patch(`${formsPath}/${form.id}`, {
    data: { consentText: 'You may write back to me and keep my answers for a year.' },
  });
  expect(changed.status()).toBe(200);
  await shown.getByTestId('intake-submit').click();
  await expect(page.getByTestId('intake-failure')).toContainText('The consent text changed');
  await expect(
    shown.getByText('You may write back to me and keep my answers for a year.'),
  ).toBeVisible();
  await expect(shown.getByTestId('intake-consent')).not.toBeChecked();
  await expect(shown.getByTestId('intake-title')).toHaveValue('Export does nothing');
  await expect(shown.getByLabel('Kind')).toHaveValue('bug');
  await expect(shown.getByLabel('Steps')).toHaveValue('Press Export.');
  await shoot(page, 'form-390-consent-changed');
  await shown.getByTestId('intake-consent').check();
  await shown.getByTestId('intake-submit').click();
  await expect(page.getByTestId('intake-thanks')).toBeVisible();

  // The board's admin reads which words the card was sent agreeing to.
  const cardsPath = `/api/v1/w/${board.workspaceId}/boards/${board.boardId}/cards`;
  const cards = (await (await api.get(cardsPath)).json()) as Schemas['Card'][];
  const card = cards.find((one) => one.title === 'Export does nothing');
  expect(card).toBeDefined();
  const consent = await api.get(`${cardsPath}/${card?.id ?? ''}/form-consent`);
  expect(consent.status()).toBe(200);
  const record = (await consent.json()) as Record<string, unknown>;
  expect(record).toMatchObject({
    cardId: card?.id,
    formId: form.id,
    consentText: 'You may write back to me and keep my answers for a year.',
  });
  expect(record.consentDigest).toMatch(/^[0-9a-f]{64}$/);

  // The option chosen is replaced on the board while the next answer is filled in.
  await page.getByTestId('intake-another').click();
  await shown.getByTestId('intake-title').fill('The page is blank');
  await shown.getByLabel('Kind').selectOption({ label: 'Bug' });
  await shown.getByLabel('Steps').fill('Open the board.');
  await shown.getByTestId('intake-consent').check();
  const option = (id: string, label: string) => ({ id, label, color: 'blue' });
  const replaced = await api.patch(`/api/v1/w/${board.workspaceId}/containers/${board.boardId}`, {
    data: {
      updatedCardProperties: [
        {
          id: 'kind',
          name: 'Kind',
          type: 'select',
          options: [option('defect', 'Defect'), option('idea', 'Idea')],
        },
      ],
    },
  });
  expect(replaced.status()).toBe(200);
  await shown.getByTestId('intake-submit').click();
  await expect(page.getByTestId('intake-failure')).toContainText(
    'The choices of Kind changed while you filled in the form.',
  );
  await expect(shown.getByLabel('Kind')).toHaveValue('');
  await expect(shown.getByText('The choice you made is no longer offered.')).toBeVisible();
  await expect(shown.getByTestId('intake-title')).toHaveValue('The page is blank');
  await expect(shown.getByTestId('intake-consent')).toBeChecked();
  await shoot(page, 'form-390-choice-gone');
  await expect(shown.getByLabel('Steps')).toHaveValue('Open the board.');
  await shown.getByLabel('Kind').selectOption({ label: 'Defect' });
  await shown.getByTestId('intake-submit').click();
  await expect(page.getByTestId('intake-thanks')).toBeVisible();
  const after = (await (await api.get(cardsPath)).json()) as Schemas['Card'][];
  expect(after.find((one) => one.title === 'The page is blank')?.properties).toMatchObject({
    kind: 'defect',
  });

  expect(errors).toEqual([]);
  await visitor.close();
  await api.dispose();
});
