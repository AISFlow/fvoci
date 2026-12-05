/**
 * Where an invited account's personal data came from (PIPA Article 20), on the real
 * server: the guest link mailed to an address says in its footer who entered the
 * address and why, and the account made through it reads in its settings that the
 * organization invited it, and what for. The settings read it once each time they
 * open.
 */
import { expect, test } from '@playwright/test';

import {
  ORG_NAME,
  apiClient,
  inbox,
  makeBoard,
  person,
  register,
  signInOnPage,
  signedIn,
  watchErrors,
} from './support.ts';

/** The request that reads the account's personal data, which the settings read the sources from. */
const PERSONAL_DATA = '/api/v1/users/me/personal-data';

test('an account made through a mailed link reads in its settings who invited it, once each opening', async ({
  page,
  baseURL,
}) => {
  if (!baseURL) throw new Error('missing live server address');
  const owner = person('sources-host');
  await register(baseURL, owner);
  const api = await signedIn(baseURL, owner);
  const board = await makeBoard(api, { title: 'Sources of an invited account' });
  const made = await api.post(`/api/v1/w/${board.workspaceId}/invitations`, {
    data: { role: 'guest', containerId: board.boardId, containerRole: 'viewer' },
  });
  expect(made.ok()).toBe(true);
  const { token } = (await made.json()) as { token: string };
  const guest = person('sources-guest');
  const mailed = await api.post(`/api/v1/w/${board.workspaceId}/invitations/mail`, {
    data: { token, recipients: [guest.email] },
  });
  expect(mailed.status()).toBe(204);
  await api.dispose();

  const received = async () =>
    (await inbox(baseURL)).find((mail) => mail.recipient === guest.email)?.decoded ?? '';
  await expect.poll(received).toContain('/invite/');
  const message = await received();
  expect(message).toMatch(
    /Why you received this: a person in .+ entered this address to invite you/,
  );
  expect(message).toContain('This address is kept with the one-use link made for you');
  expect(message).toContain('is told which organization gave the address');
  expect(message).not.toContain('lets in only');
  expect(message).toContain('Articles 20 and 37');
  const own = /\/invite\/([\w-]+)/.exec(message)?.[1];
  if (!own) throw new Error('the message has no link of its own');
  const accepting = await apiClient(baseURL);
  const accepted = await accepting.post('/api/v1/invitations/accept', {
    data: { token: own, account: guest },
  });
  expect(accepted.ok()).toBe(true);
  await accepting.dispose();

  const errors = watchErrors(page);
  let reads = 0;
  page.on('request', (request) => {
    if (request.method() === 'GET' && new URL(request.url()).pathname === PERSONAL_DATA) reads += 1;
  });
  await page.goto('/');
  await signInOnPage(page, guest);
  const dialog = page.getByTestId('settings-dialog');
  const sources = dialog.getByTestId('collection-source');
  for (const opening of [1, 2]) {
    await page.getByTestId('open-settings').click();
    await expect(dialog).toBeVisible();
    await expect(sources).toHaveCount(1);
    await expect(sources).toHaveAttribute('data-kind', 'invitation');
    await expect(sources).toContainText(
      `A person in ${ORG_NAME} entered your email address to invite you.`,
    );
    await expect(sources).toContainText('Used to deliver the invitation and let you in.');
    expect(reads).toBe(opening);
    await page.keyboard.press('Escape');
    await expect(dialog).toBeHidden();
  }
  expect(errors).toEqual([]);
});
