/**
 * Accounts on the real server: making one, signing in and out. The session
 * is the server's cookie; the page never sees it.
 */
import { expect, test } from '@playwright/test';

import { boardLink } from '../e2e/shell.support.ts';

import {
  ADMIN,
  ORG_NAME,
  apiClient,
  boardPath,
  invitation,
  makeBoard,
  person,
  register,
  signedIn,
  signInOnPage,
  uniqueName,
  watchErrors,
  WELCOME_TITLE,
} from './support.ts';

test.use({ locale: 'en-US' });

test('somebody invited makes an account on the page of the invitation, and signs out again', async ({
  page,
  baseURL,
}) => {
  const errors = watchErrors(page);
  const who = person('newcomer');
  const token = await invitation(baseURL ?? '');

  await page.goto(`/invite/${token}`);
  await expect(page.getByTestId('invite-summary')).toHaveText(
    `${ADMIN.username} invited you to ${ORG_NAME}`,
  );
  const form = page.getByTestId('invite-register-form');
  // The address, a name and the password: no handle, which the server makes of the address.
  await expect(form.getByLabel(/username|handle/i)).toHaveCount(0);
  await form.getByLabel(/email/i).fill(who.email);
  await form.getByLabel(/^password$/i).fill(who.password);
  await form.getByLabel(/^confirm password$/i).fill('different password');
  await form.getByRole('button', { name: /^create account and join$/i }).click();
  await expect(form.getByTestId('problem-password-confirm')).toHaveText('Passwords do not match.');
  await expect(form.getByLabel(/^confirm password$/i)).toBeFocused();
  await form.getByLabel(/^confirm password$/i).fill(who.password);
  await form.getByRole('button', { name: /^create account and join$/i }).click();

  // Signed in at once, in the organization of the invitation; the address is the organization's.
  await expect(page.getByTestId('app-shell')).toBeVisible();
  await expect(page).toHaveURL(/\/w\/[^/]+/);
  // A member starts with a board of their own: the welcome board, which the app opens.
  await expect(boardLink(page, WELCOME_TITLE)).toBeVisible();

  // The session outlives a reload: it is the server's cookie.
  await page.reload();
  await expect(page.getByTestId('app-shell')).toBeVisible();

  await page.getByTestId('open-settings').click();
  const settings = page.getByTestId('settings-dialog');
  await expect(settings.getByTestId('signed-in-as')).toHaveText(`Signed in as ${who.username}`);
  await settings.getByRole('button', { name: 'Sign out' }).click();

  await expect(page.getByTestId('sign-in-form')).toBeVisible();
  // Signed out on the server too: a reload asks again.
  await page.reload();
  await expect(page.getByTestId('sign-in-form')).toBeVisible();

  await signInOnPage(page, who);
  expect(errors).toEqual([]);
});

test('an account that is refused on the page of an invitation says what is wrong beside each field', async ({
  page,
  baseURL,
}) => {
  const errors = watchErrors(page);
  const who = person('careless');
  const taken = person('earlier');
  await register(baseURL ?? '', taken);
  const token = await invitation(baseURL ?? '');

  await page.goto(`/invite/${token}`);
  const form = page.getByTestId('invite-register-form');
  const email = form.getByLabel(/email/i);
  const name = form.getByLabel(/^name \(optional\)$/i);
  const password = form.getByLabel(/^password$/i);
  const confirmPassword = form.getByLabel(/^confirm password$/i);
  const submit = form.getByRole('button', { name: /^create account and join$/i });

  // Three fields that the browser's own check lets through and the server
  // refuses: an address that is too long, a name that is too long, a short password.
  await email.fill(`${'a'.repeat(250)}@example.test`);
  await name.fill('n'.repeat(65));
  await password.fill('short');
  await confirmPassword.fill('short');
  await submit.click();
  // All three are told at once, each beside its field.
  await expect(form.getByTestId('problem-email')).toHaveText('This is too long.');
  await expect(form.getByTestId('problem-displayName')).toHaveText(
    'A display name has at most 64 characters.',
  );
  await expect(form.getByTestId('problem-password')).toHaveText('Use at least 8 characters.');
  await expect(form.getByRole('alert')).toHaveCount(3);
  await expect(email).toHaveAttribute('aria-invalid', 'true');
  await expect(email).toHaveAttribute('aria-describedby', 'account-email-problem');
  // The first field that is wrong is where the reader goes on.
  await expect(email).toBeFocused();

  // Two put right: the third is the only one still told.
  await email.fill(who.email);
  await name.fill('');
  await submit.click();
  await expect(form.getByTestId('problem-password')).toHaveText('Use at least 8 characters.');
  await expect(form.getByRole('alert')).toHaveCount(1);
  await expect(email).not.toHaveAttribute('aria-invalid');
  await expect(password).toBeFocused();

  // What the server finds only when it looks things up is told beside its field too.
  await password.fill(who.password);
  await confirmPassword.fill(who.password);
  await email.fill(taken.email.toUpperCase());
  await submit.click();
  await expect(form.getByTestId('problem-email')).toHaveText(
    'An account with that email address exists already.',
  );
  await expect(form.getByRole('alert')).toHaveCount(1);

  // With everything right the account is made, let in and signed in.
  await email.fill(who.email);
  await submit.click();
  await expect(page.getByTestId('app-shell')).toBeVisible();
  expect(errors).toEqual([]);
});

test('somebody with an account signs in on the page of an invitation, and joins with it', async ({
  page,
  baseURL,
}) => {
  const who = person('returning');
  await register(baseURL ?? '', who);
  const token = await invitation(baseURL ?? '');

  await page.goto(`/invite/${token}`);
  await page.getByRole('button', { name: 'Have an account? Sign in' }).click();
  const form = page.getByTestId('invite-sign-in-form');
  await form.getByLabel(/^email address$/i).fill(who.email);
  await form.getByLabel(/^password$/i).fill('not the password');
  await form.getByRole('button', { name: /^sign in and join$/i }).click();
  await expect(form.getByRole('alert')).toHaveText('The email address or the password is wrong.');
  await form.getByLabel(/^password$/i).fill(who.password);
  await form.getByRole('button', { name: /^sign in and join$/i }).click();
  await expect(page.getByTestId('app-shell')).toBeVisible();

  // Signed in, the page of an invitation asks for one press and no more.
  await page.goto(`/invite/${token}`);
  await expect(page.getByText(`You are signed in as ${who.username}.`)).toBeVisible();
  await page.getByTestId('invite-join').click();
  await expect(page.getByTestId('app-shell')).toBeVisible();
});

test('a link that lets nobody in says so, to whoever opens it', async ({ page, baseURL }) => {
  await invitation(baseURL ?? '');
  await page.goto('/invite/no-such-link');
  const told = page.getByTestId('invite-unavailable');
  await expect(told.getByRole('heading')).toHaveText('This invite link cannot be used');
  await expect(page.getByTestId('invite-register-form')).toHaveCount(0);
  await told.getByRole('link', { name: 'Go to the first page' }).click();
  await expect(page.getByTestId('sign-in-form')).toBeVisible();
});

test('an account signs in at its address in any letter case, and two whose addresses begin alike get handles of their own', async ({
  page,
  baseURL,
  browser,
}) => {
  const byEmail = person('mailer');
  await register(baseURL ?? '', byEmail);
  await page.goto('/');
  await signInOnPage(page, { ...byEmail, email: byEmail.email.toUpperCase() });
  await expect(boardLink(page, WELCOME_TITLE)).toBeVisible();
  // A handle is no address: the server signs nobody in by it.
  const anonymous = await apiClient(baseURL ?? '');
  const byHandle = await anonymous.post('/api/v1/login', {
    data: { username: byEmail.username, password: byEmail.password },
  });
  expect(byHandle.status()).toBe(401);
  await anonymous.dispose();

  // Two people whose addresses have one part before the @, each on an invitation page
  // of their own: the first is given that part, the second the part numbered.
  const token = await invitation(baseURL ?? '');
  const local = uniqueName('twin');
  const handles: string[] = [];
  for (const domain of ['a.example.test', 'b.example.test']) {
    const context = await browser.newContext({ locale: 'en-US' });
    const other = await context.newPage();
    await other.goto(`/invite/${token}`);
    const form = other.getByTestId('invite-register-form');
    await form.getByLabel(/email/i).fill(`${local}@${domain}`);
    await form.getByLabel(/^password$/i).fill(byEmail.password);
    await form.getByLabel(/^confirm password$/i).fill(byEmail.password);
    await form.getByRole('button', { name: /^create account and join$/i }).click();
    await expect(other.getByTestId('app-shell')).toBeVisible();
    const me = await other.request.get('/api/v1/users/me');
    handles.push(((await me.json()) as { username: string }).username);
    await context.close();
  }
  expect(handles).toEqual([local, `${local}-2`]);
});

test('a wrong password is told, and nothing else happens', async ({ page, baseURL }) => {
  const who = person('forgetful');
  await register(baseURL ?? '', who);

  await page.goto('/');
  const form = page.getByTestId('sign-in-form');
  await form.getByLabel(/^email address$/i).fill(who.email);
  await form.getByLabel(/^password$/i).fill('not the password');
  await form.getByRole('button', { name: /^sign in$/i }).click();
  await expect(form.getByRole('alert')).toHaveText('The email address or the password is wrong.');
  await expect(page.getByTestId('app-shell')).toHaveCount(0);
});

test('the sign-in page offers no account once the server has its organization, and says what to ask for', async ({
  page,
  baseURL,
}) => {
  await invitation(baseURL ?? '');

  await page.goto('/');
  await expect(page.getByTestId('sign-in-form')).toBeVisible();
  await expect(page.getByTestId('invitation-needed')).toHaveText(
    'No account yet? Ask an administrator of your organization for an invite link.',
  );
  await expect(page.getByRole('button', { name: /create an account/i })).toHaveCount(0);
});

test('a session that ends on an open board, and somebody else signs in on that page, shows only theirs', async ({
  page,
  context,
  baseURL,
}) => {
  const base = baseURL ?? '';
  const owner = person('leaver');
  const next = person('arriver');
  await register(base, owner);
  await register(base, next);
  const api = await signedIn(base, owner);
  const board = await makeBoard(api, {
    title: 'Private plans',
    cards: [{ title: 'Secret step', status: 'To do' }],
  });
  await api.dispose();

  const errors = watchErrors(page);
  await page.goto(boardPath(board, board.viewId));
  await signInOnPage(page, owner);
  await expect(page.getByText('Secret step')).toBeVisible();
  // Something to undo, in this session.
  await page.getByRole('button', { name: 'New card in To do' }).click();
  await page.getByTestId('card-title').fill('Another step');
  await page.goBack();
  const undo = page.getByRole('button', { name: 'Undo' });
  await expect(undo).toBeEnabled();

  // The session ends (the cookie is gone); the next request tells, and the
  // page asks to sign in.
  await context.clearCookies();
  await page.getByText('Secret step').click();
  await expect(page.getByTestId('sign-in-form')).toBeVisible();

  // Somebody else signs in on the same page: nothing of the first session stays.
  await signInOnPage(page, next);
  await expect(page.getByTestId('app-shell')).toBeVisible();
  await expect(page.getByText('Secret step')).toHaveCount(0);
  await expect(page.getByTestId('sidebar').getByText('Private plans')).toHaveCount(0);
  // Nor what the first one could undo.
  await expect(undo).toBeDisabled();
  expect(errors).toEqual([]);
});
