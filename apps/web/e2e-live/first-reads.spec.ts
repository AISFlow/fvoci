/**
 * What the page asks the real server once and no more: the reader's
 * workspaces as the app starts (the organization they administer is found
 * among those, not by reading them again), the workspace it enters, read in
 * one request with its people, sidebar and lists (`getWorkspaceEntry`) and
 * not list by list, a board it opens, read in one request with the people it
 * names (`getBoardSnapshot`) and not read by read with a lookup of the names
 * after, and the visit of a wiki that the reader goes to without a page in the
 * address, told with the page it opens on rather than first without it.
 */
import { expect, test } from '@playwright/test';

import { boardPath, makeBoard, person, register, signedIn, watchErrors } from './support.ts';

test.use({ locale: 'en-US' });

interface Visit {
  containerId: string;
  cardId?: string;
}

test('the workspaces are read once, and a wiki is told as visited once, with its page', async ({
  browser,
  baseURL,
}) => {
  const base = baseURL ?? '';
  const owner = person('reads-once');
  await register(base, owner);
  // The entry of the workspace brings the ten oldest accounts the reader sees, and the
  // reader: one who came after ten others is on the board, and comes with its snapshot.
  await Promise.all(Array.from({ length: 10 }, (_, at) => register(base, person(`older-${at}`))));
  const helper = person('reads-once-helper');
  await register(base, helper);
  const api = await signedIn(base, owner);
  const idOf = async (who: Parameters<typeof signedIn>[1]): Promise<string> => {
    const theirs = await signedIn(base, who);
    const { id } = (await (await theirs.get('/api/v1/users/me')).json()) as { id: string };
    await theirs.dispose();
    return id;
  };
  const helperId = await idOf(helper);
  const board = await makeBoard(api, {
    title: 'Plans',
    cards: [{ title: 'Kick-off' }],
    members: [{ who: helper, role: 'editor' }],
  });
  const inWorkspace = `/api/v1/w/${board.workspaceId}`;
  const made = await api.post(`${inWorkspace}/wikis`, {
    data: { title: 'Handbook', visibility: 'private' },
  });
  expect(made.ok(), await made.text()).toBe(true);
  const wiki = (await made.json()) as { id: string };
  const written = await api.post(`${inWorkspace}/wikis/${wiki.id}/pages`, {
    data: { title: 'Welcome' },
  });
  expect(written.ok(), await written.text()).toBe(true);
  const firstPage = (await written.json()) as { id: string };

  const context = await browser.newContext({
    baseURL: base,
    storageState: await api.storageState(),
    locale: 'en-US',
  });
  const page = await context.newPage();
  const errors = watchErrors(page);
  const lists: string[] = [];
  const entered: string[] = [];
  /** What the workspace was read with before its entry, a list each. */
  const listByList = ['users', 'categories', 'boards', 'wikis', 'diaries', 'courses', 'trips'].map(
    (list) => `${inWorkspace}/${list}`,
  );
  const ofBoard: string[] = [];
  /** What the page asked the names of, a request each. */
  const asked: string[][] = [];
  /** Whom the entries of the workspace brought. */
  const brought: string[] = [];
  page.on('response', async (response) => {
    if (new URL(response.url()).pathname !== `${inWorkspace}/entry` || !response.ok()) return;
    const entry = (await response.json()) as { users: { id: string }[] };
    brought.push(...entry.users.map((user) => user.id));
  });
  /** What the board was read with before its snapshot, a read each. */
  const readByRead = [
    `${inWorkspace}/containers/${board.boardId}`,
    `${inWorkspace}/boards/${board.boardId}/views`,
    `${inWorkspace}/boards/${board.boardId}/cards`,
    `${inWorkspace}/containers/${board.boardId}/members`,
    `${inWorkspace}/containers/${board.boardId}/my-permissions`,
  ];
  page.on('request', (request) => {
    const { pathname } = new URL(request.url());
    if (pathname === '/api/v1/users/me/workspaces') lists.push(request.url());
    const read = request.method() === 'GET';
    if (read && (pathname === `${inWorkspace}/entry` || listByList.includes(pathname)))
      entered.push(pathname);
    const snapshot = pathname === `${inWorkspace}/boards/${board.boardId}/snapshot`;
    if (read && (snapshot || readByRead.includes(pathname)))
      ofBoard.push(`${request.method()} ${pathname}`);
    if (request.method() === 'POST' && pathname === `${inWorkspace}/users`)
      asked.push(request.postDataJSON() as string[]);
  });
  const visits: Visit[] = [];
  /** Settles once the server has told the reader as being on `pageId`. */
  let toldOn: (pageId: string) => Promise<void> = () => Promise.reject(new Error('no socket'));
  page.on('websocket', (socket) => {
    socket.on('framesent', ({ payload }) => {
      if (typeof payload !== 'string') return;
      const sent = JSON.parse(payload) as { type?: string } & Visit;
      if (sent.type === 'setPresence') visits.push(sent);
    });
    toldOn = (pageId) =>
      socket
        .waitForEvent('framereceived', {
          predicate: ({ payload }) => {
            if (typeof payload !== 'string') return false;
            const told = JSON.parse(payload) as {
              type?: string;
              people?: { cardIds: string[] }[];
            };
            return (
              told.type === 'presenceChanged' &&
              (told.people ?? []).some((one) => one.cardIds.includes(pageId))
            );
          },
        })
        .then(() => undefined);
  });

  // The organization the reader administers is found in a single membership read: the sidebar leads to it.
  const administered = page.waitForResponse((response) =>
    new URL(response.url()).pathname.endsWith('/api/v1/users/me/organizations'),
  );
  await page.goto(boardPath(board, board.viewId));
  await expect(page.getByText('Kick-off')).toBeVisible();
  // The board is read in one request, with the names it carries: none is looked up after.
  const opened = `GET ${inWorkspace}/boards/${board.boardId}/snapshot`;
  expect(ofBoard).toEqual([opened]);
  await expect(page.getByTestId('board-page')).toBeVisible();
  await administered;
  expect(lists).toHaveLength(1);
  // Read again, at most, as the live connection opens (a resync): by its entry still.
  expect(entered).toContain(`${inWorkspace}/entry`);
  expect(entered.filter((path) => path !== `${inWorkspace}/entry`)).toEqual([]);

  // To the wiki by its address alone: it opens on its first page.
  const onPage = toldOn(firstPage.id);
  await page.getByTestId('sidebar').locator(`li[data-board="${wiki.id}"] > a`).click();
  await expect(page).toHaveURL(`/w/${board.workspaceId}/wikis/${wiki.id}/${firstPage.id}`);
  await onPage;
  const ofWiki = visits.filter((visit) => visit.containerId === wiki.id);
  expect(ofWiki).toEqual([expect.objectContaining({ cardId: firstPage.id })]);

  expect(lists).toHaveLength(1);
  // Read again, at most, as the live connection opens (a resync): by its snapshot still.
  expect(ofBoard.filter((asked) => asked !== opened)).toEqual([]);
  // A lookup asks only for whom the visit does not hold, so for nobody an entry brought;
  // reading again everyone held (a resync) asks for those too, and is no lookup.
  expect(brought).not.toEqual([]);
  const lookups = asked.filter((ids) => !ids.some((id) => brought.includes(id)));
  expect(lookups).toEqual([]);
  // The helper, on the board, came with its snapshot alone: no entry brought them.
  expect(brought).not.toContain(helperId);
  expect(errors).toEqual([]);
  await context.close();
});
