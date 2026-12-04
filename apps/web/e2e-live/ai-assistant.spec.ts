/**
 * The AI assistant on the real server, against its fake Anthropic API
 * (`tools/fake-anthropic.ts`, which answers in two pieces a while apart):
 * - The organization's administrator turns it on, on the organization's screen,
 *   with the operator's key.
 * - A member asks it about a card, in the card's dialog, and about a page of a
 *   wiki. The answer shows piece by piece as it comes, and is put at the end of
 *   the body.
 * - What reached the provider is the card's title and the member's words.
 * - A diary shows no assistant. Asked about by its identifiers, the server
 *   sends nothing of it anywhere.
 * The assistant is turned off again at the end, for the tests after this one.
 */
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

import { primaryKey } from '../e2e/keyboard.support.ts';
import { nameThePage, newWiki } from '../e2e/wiki.support.ts';
import { HWP_TEXT, koreanHwpx } from '../tests/support/hwp-files.ts';

import {
  ADMIN,
  boardPath,
  invitation,
  makeBoard,
  person,
  register,
  type Schemas,
  serverPlaces,
  signedIn,
  signInOnPage,
  watchErrors,
} from './support.ts';

test.use({ locale: 'en-US' });

interface ProviderRequest {
  method: string;
  path: string;
  body: unknown;
}

/** Every request that reached the fake Anthropic API of the live server. */
function anthropicUrl(base: string): string {
  const { anthropic } = serverPlaces(base);
  if (!anthropic) throw new Error('the live server has no fake Anthropic API');
  return anthropic;
}

async function providerRequests(base: string): Promise<ProviderRequest[]> {
  return (await (await fetch(`${anthropicUrl(base)}/_fake/requests`)).json()) as ProviderRequest[];
}

async function holdSecondChunk(base: string): Promise<void> {
  const res = await fetch(`${anthropicUrl(base)}/_fake/hold`, { method: 'POST' });
  if (!res.ok) throw new Error('failed to arm fake Anthropic stream gate');
}

async function releaseSecondChunk(base: string): Promise<void> {
  const res = await fetch(`${anthropicUrl(base)}/_fake/release`, { method: 'POST' });
  if (!res.ok) throw new Error('failed to release fake Anthropic stream gate');
}

/** The organization the administrator administers. */
async function administered(api: APIRequestContext): Promise<string> {
  const organizations = (await (
    await api.get('/api/v1/users/me/organizations')
  ).json()) as Schemas['UserOrganization'][];
  const orgId = organizations.find((one) => one.role === 'admin')?.id;
  if (!orgId) throw new Error('the administrator administers no organization');
  return orgId;
}

/** Asks the assistant in the open panel; the answer is seen coming in its first piece, then whole. */
async function ask(page: Page, base: string, action: 'checklist' | 'summarize'): Promise<void> {
  const panel = page.getByTestId('ai-assist-panel');
  await holdSecondChunk(base);
  const result = panel.getByTestId('ai-assist-result');
  let held = true;
  try {
    await panel.getByTestId(`ai-assist-${action}`).click();
    await expect(result).toHaveText('- [ ] 배포');
    await expect(result).toHaveAttribute('aria-busy', 'true');
    held = false;
    await releaseSecondChunk(base);
  } finally {
    if (held) await releaseSecondChunk(base).catch(() => undefined);
  }
  await expect(result).toHaveText('- [ ] 배포 준비');
  await expect(result).toHaveAttribute('aria-busy', 'false');
}

test('the assistant: turned on by the administrator, streamed on a card and a page, and never by a diary', async ({
  browser,
  baseURL,
}) => {
  // Two people, each in a browser of their own, through four screens.
  test.setTimeout(120_000);
  const base = baseURL ?? '';
  // The administrator, made by the first tests, or here when this one runs alone.
  await invitation(base);
  const admin = await signedIn(base, ADMIN);
  const orgId = await administered(admin);
  try {
    // The administrator turns it on: the operator's key is the one used.
    const adminPage = await (await browser.newContext({ locale: 'en-US' })).newPage();
    const adminErrors = watchErrors(adminPage);
    await adminPage.goto('/');
    await signInOnPage(adminPage, ADMIN);
    await adminPage.goto(`/org/${orgId}`);
    const settings = adminPage.getByTestId('org-ai');
    await expect(settings.getByTestId('org-ai-source')).toHaveText(/operator's key/);
    await expect(settings.getByTestId('org-ai-save')).toBeEnabled();
    await expect(settings.getByTestId('org-ai-enabled')).toHaveAttribute('aria-checked', 'false');
    await settings.getByTestId('org-ai-enabled').click();
    await settings.getByTestId('org-ai-save').click();
    await expect(settings.getByTestId('org-ai-notice')).toHaveText('Saved.');
    await expect(adminPage.getByTestId('org-records')).toContainText('changed the AI assistant');
    expect(adminErrors).toEqual([]);
    await adminPage.context().close();

    // A member asks about a card and puts the checklist in its body.
    const member = person('ai-member');
    await register(base, member);
    const api = await signedIn(base, member);
    const board = await makeBoard(api, { title: 'Launch plan', cards: [{ title: 'Release' }] });
    const cardId = board.cards.Release ?? '';
    const page = await (await browser.newContext({ locale: 'en-US' })).newPage();
    const errors = watchErrors(page);
    await page.goto(boardPath(board, board.viewId, cardId));
    await signInOnPage(page, member);
    await expect(page.getByTestId('card-body')).toHaveAttribute('data-editor', 'ready');
    await page.getByTestId('ai-assist').click();
    await page.getByTestId('ai-assist-prompt').fill('Keep it short');
    const before = (await providerRequests(base)).length;
    await ask(page, base, 'checklist');
    await page.getByTestId('ai-assist-insert').click();
    await expect(page.getByTestId('ai-assist-panel').getByRole('status')).toHaveText(
      'Added to the end of the body.',
    );
    await expect(page.getByTestId('card-body')).toContainText('배포 준비');
    await expect(page.getByTestId('card-body').getByRole('checkbox')).toHaveCount(1);

    // What reached the provider: one message, streamed, with the card's title and the words.
    const sent = (await providerRequests(base)).slice(before);
    expect(sent.map((one) => [one.method, one.path])).toEqual([['POST', '/v1/messages']]);
    const message = JSON.stringify(sent[0]?.body);
    expect(message).toContain('Release');
    expect(message).toContain('Keep it short');
    expect((sent[0]?.body as { stream?: unknown }).stream).toBe(true);

    // And about a page of a wiki.
    await page.keyboard.press('Escape');
    await page.goto(`/w/${board.workspaceId}`);
    await newWiki(page, 'Handbook');
    await page.getByTestId('wiki-first-page').click();
    await nameThePage(page, 'Launch notes');
    await expect(page.getByTestId('page-body')).toHaveAttribute('data-editor', 'ready');
    await page.getByTestId('ai-assist').click();
    await ask(page, base, 'summarize');
    await page.getByTestId('ai-assist-insert').click();
    await expect(page.getByTestId('page-body')).toContainText('배포 준비');
    expect(JSON.stringify((await providerRequests(base)).at(-1)?.body)).toContain('Launch notes');

    // Course unit with attached `.hwpx`: attachment text is included by default, omitted when
    // toggled off, and `quiz` inserts 3 collapsible `details` blocks undone in one Mod+Z.
    const course = (await (
      await api.post(`/api/v1/w/${board.workspaceId}/courses`, {
        data: { title: 'Rust Ownership', visibility: 'open' },
      })
    ).json()) as Schemas['Container'];
    const uploadedHwpx = (await (
      await api.post(`/api/v1/w/${board.workspaceId}/containers/${course.id}/files`, {
        multipart: {
          file: { name: '강의안.hwpx', mimeType: 'application/hwp+zip', buffer: koreanHwpx() },
        },
      })
    ).json()) as { fileId: string };
    const unit = (await (
      await api.post(`/api/v1/w/${board.workspaceId}/courses/${course.id}/units`, {
        data: { kind: 'unit', parentId: '', title: 'Ownership Rules' },
      })
    ).json()) as { id: string; updatedAt: number };
    const patchUnit = await api.patch(
      `/api/v1/w/${board.workspaceId}/courses/${course.id}/units/${unit.id}`,
      {
        data: {
          readAt: unit.updatedAt,
          body: {
            type: 'doc',
            content: [
              { type: 'paragraph', content: [{ type: 'text', text: 'Unit lecture summary' }] },
              { type: 'file', attrs: { fileId: uploadedHwpx.fileId } },
            ],
          },
        },
      },
    );
    expect(patchUnit.ok()).toBe(true);

    await page.goto(`/w/${board.workspaceId}/courses/${course.id}/${unit.id}`);
    await expect(page.getByTestId('unit-body')).toHaveAttribute('data-editor', 'ready');
    await page.getByTestId('ai-assist').click();
    const panel = page.getByTestId('ai-assist-panel');
    await expect(panel.getByTestId('ai-assist-include-attachments')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    await panel.getByTestId('ai-assist-quiz').click();
    await expect(panel.getByTestId('ai-assist-result')).toContainText('Q1. 핵심 소유권 규칙');
    await expect(panel.getByTestId('ai-assist-result')).toHaveAttribute('aria-busy', 'false');
    const quizRequestJson = JSON.stringify((await providerRequests(base)).at(-1)?.body);
    expect(quizRequestJson).toContain('[강의안.hwpx]');
    expect(quizRequestJson).toContain(HWP_TEXT.body);
    expect(quizRequestJson).toContain(HWP_TEXT.second);

    // Insert collapsible details quiz into live Yjs unit body, expand answer, then single Mod+Z undo.
    await panel.getByTestId('ai-assist-insert').click();
    await expect(panel.getByRole('status')).toHaveText('Added to the end of the body.');
    await page.keyboard.press('Escape');
    const quizToggles = page.getByTestId('unit-body').locator('[data-details]');
    await expect(quizToggles).toHaveCount(3);
    await expect(quizToggles.first().locator('[data-details-summary]')).toContainText(
      'Q1. 핵심 소유권 규칙',
    );
    const chevron = quizToggles.first().locator('button.doc-details-button');
    await chevron.click();
    await expect(chevron).toHaveAttribute('aria-expanded', 'true');
    await expect(quizToggles.first().locator('[data-details-content]')).toContainText(
      '각 값은 하나의 소유자만 가집니다.',
    );
    await page.getByTestId('unit-body').locator('[contenteditable] p').first().click();
    await page.keyboard.press(await primaryKey(page, 'z'));
    await expect(quizToggles).toHaveCount(0);

    // Turning off `includeAttachments` omits the attached `.hwpx` text from the AI request.
    await page.getByTestId('ai-assist').click();
    await panel.getByTestId('ai-assist-include-attachments').click();
    await expect(panel.getByTestId('ai-assist-include-attachments')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    await panel.getByTestId('ai-assist-summarize').click();
    await expect(panel.getByTestId('ai-assist-result')).toHaveText('- [ ] 배포 준비');
    const withoutAttJson = JSON.stringify((await providerRequests(base)).at(-1)?.body);
    expect(withoutAttJson).not.toContain('[강의안.hwpx]');
    expect(withoutAttJson).not.toContain(HWP_TEXT.body);
    await page.keyboard.press('Escape');

    // A diary: no assistant on its page, and nothing of it sent, however it is named.
    const workspaces = (await (
      await api.get('/api/v1/users/me/workspaces')
    ).json()) as Schemas['UserWorkspace'][];
    const own = workspaces.find((workspace) => workspace.kind === 'personal');
    if (!own) throw new Error('no own space');
    const diary = (await (
      await api.post(`/api/v1/w/${own.id}/diaries`, { data: { ifNone: true } })
    ).json()) as Schemas['Container'];
    await page.goto(`/w/${own.id}/diaries/${diary.id}`);
    await expect(page.getByTestId('diary-page')).toBeVisible();
    await expect(page.getByTestId('ai-assist')).toHaveCount(0);
    const asked = (await providerRequests(base)).length;
    const aboutTheDiary = { containerId: diary.id, blockId: diary.id, action: 'summarize' };
    for (const workspaceId of [own.id, board.workspaceId]) {
      const answer = await api.post(`/api/v1/w/${workspaceId}/ai/assist`, { data: aboutTheDiary });
      expect(answer.ok(), `about the diary in ${workspaceId}`).toBe(false);
    }
    expect(
      (
        await api.post(`/api/v1/w/${board.workspaceId}/ai/assist`, { data: aboutTheDiary })
      ).status(),
    ).toBe(404);
    expect((await providerRequests(base)).length).toBe(asked);
    expect(errors).toEqual([]);
    await api.dispose();
  } finally {
    await admin.put(`/api/v1/org/${orgId}/ai`, { data: { enabled: false, model: '' } });
    await admin.dispose();
  }
});
