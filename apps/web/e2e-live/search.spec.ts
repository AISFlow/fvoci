/**
 * The search of the workspace on the real server: the titles of the
 * workspace are offered at once, and the server adds what they do not hold:
 * a board with the words in another order, and a hidden one, said hidden.
 */
import { expect, test } from '@playwright/test';

import {
  boardMenu,
  chooseFromMenu,
  searchFromSidebar,
  searchPlace,
  sidebar,
} from '../e2e/shell.support.ts';

import {
  boardPath,
  makeBoard,
  person,
  register,
  signedIn,
  signInOnPage,
  watchErrors,
} from './support.ts';

test.use({ locale: 'en-US' });

test('the search finds boards on the server beyond what the sidebar shows', async ({
  page,
  baseURL,
}) => {
  const base = baseURL ?? '';
  const owner = person('seeker');
  await register(base, owner);
  const api = await signedIn(base, owner);
  const word = `kiwi${Date.now().toString(36)}`;
  const shown = await makeBoard(api, { title: `Orchard ${word} plan` });
  await makeBoard(api, { title: `Hidden ${word} notes` });

  const errors = watchErrors(page);
  await page.goto(boardPath(shown, shown.viewId));
  await signInOnPage(page, owner);
  await chooseFromMenu(page, boardMenu(page, `Hidden ${word} notes`), 'hide');

  const field = page.getByTestId('search-field');

  // The words in another order: no title holds them, the server finds the board.
  const answered = page.waitForResponse((answer) => answer.url().includes('/boards/search?q=plan'));
  await searchFromSidebar(page, `plan ${word.toUpperCase()}`);
  await answered;
  await expect(searchPlace(page, 'jumps', word)).toHaveCount(0);
  await expect(searchPlace(page, 'more', `Orchard ${word} plan`)).toBeVisible();

  // A hidden board is found by its title, and said to be hidden.
  await field.fill(`hidden ${word}`);
  const hidden = searchPlace(page, 'jumps', `Hidden ${word} notes`);
  await expect(hidden.locator('[data-place-note]')).toHaveText('Hidden');
  await expect(hidden).toHaveAttribute('aria-label', `Hidden ${word} notes, Hidden`);
  // And in another order, by the server, said hidden as well.
  await field.fill(`notes ${word}`);
  await expect(
    searchPlace(page, 'more', `Hidden ${word} notes`).locator('[data-place-note]'),
  ).toHaveText('Hidden');
  await expect(
    sidebar(page).getByRole('link', { name: `Hidden ${word} notes`, exact: true }),
  ).toHaveCount(0);

  // Opened from the results.
  await field.fill(`plan ${word}`);
  await searchPlace(page, 'more', `Orchard ${word} plan`).click();
  await expect(page.getByTestId('search-dialog')).toHaveCount(0);
  await expect(page).toHaveURL(new RegExp(boardPath(shown)));
  await expect(page.locator('[data-problem]')).toHaveCount(0);

  await api.dispose();
  expect(errors).toEqual([]);
});
