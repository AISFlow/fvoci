/**
 * The insights of a board reached by a public link (`/shared/…`, its API
 * served here as the server serves it): counted and opened like any board,
 * but the view is not the reader's to filter, and the people the cards name
 * are unknown to the reader, not deleted.
 *
 * | card              | status | owner                    |
 * |-------------------|--------|--------------------------|
 * | Write the brief   | To do  |                          |
 * | Check the figures | Done   | someone the reader lacks |
 * | Send it out       | To do  | someone the reader lacks |
 */
import { expect, test, type Page } from '@playwright/test';

import {
  cards,
  drill,
  header,
  insights,
  kpi,
  marks,
  openInsights,
} from './board-insights.support.ts';
import { dialog as cardDialog } from './kanban.support.ts';

const BOARD_ID = '01930000-0000-7000-8000-00000000cc01';
const STRANGER = '01930000-0000-7000-8000-00000000cc09';
const BASE = `/api/v1/shared/${BOARD_ID}`;
const STAMPS = { createdBy: '', modifiedBy: '', createdAt: 1, updatedAt: 1 };

const CARDS = [
  { id: '01930000-0000-7000-8000-00000000cc11', title: 'Write the brief', owner: '' },
  { id: '01930000-0000-7000-8000-00000000cc12', title: 'Check the figures', owner: STRANGER },
  { id: '01930000-0000-7000-8000-00000000cc13', title: 'Send it out', owner: STRANGER },
].map((one) => ({
  ...one,
  values: { status: one.title === 'Check the figures' ? 'done' : 'todo', owner: one.owner },
}));
type Made = (typeof CARDS)[number];

const CONTAINER = {
  ...STAMPS,
  id: BOARD_ID,
  workspaceId: '',
  kind: 'board',
  title: 'Open plan',
  visibility: 'private',
  icon: '',
  description: '',
  cardProperties: [
    {
      id: 'status',
      name: 'Status',
      type: 'select',
      options: [
        { id: 'todo', label: 'To do', color: 'gray' },
        { id: 'done', label: 'Done', color: 'green' },
      ],
    },
    { id: 'owner', name: 'Owner', type: 'person', options: [] },
  ],
  properties: {},
};

const VIEW = {
  ...STAMPS,
  id: '01930000-0000-7000-8000-00000000cc02',
  containerId: BOARD_ID,
  parentId: '',
  type: 'view',
  title: 'Table',
  body: null,
  fields: { viewType: 'table' },
};

/** A card as `/cards` lists it. */
const cardOf = (one: Made) => ({
  ...STAMPS,
  id: one.id,
  boardId: BOARD_ID,
  parentId: '',
  title: one.title,
  icon: '',
  isTemplate: false,
  order: one.id,
  number: null,
  properties: one.values,
});

/** A card as `/blocks?type=card` gives it, with the body a list leaves out. */
const blockOf = (one: Made) => ({
  ...STAMPS,
  id: one.id,
  containerId: BOARD_ID,
  parentId: '',
  type: 'card',
  title: one.title,
  body: null,
  fields: { properties: one.values, order: one.id },
});

/** Serves the board of the link; anything else the link does not reach. */
async function serveSharedBoard(page: Page): Promise<void> {
  await page.route('**/api/v1/**', async (route) => {
    const url = new URL(route.request().url());
    const type = url.searchParams.get('type');
    const page = url.searchParams.get('page');
    if (url.pathname === BASE) {
      await route.fulfill({ json: CONTAINER });
    } else if (url.pathname === `${BASE}/blocks` && type === 'view') {
      await route.fulfill({ json: [VIEW] });
    } else if (url.pathname === `${BASE}/blocks` && type === 'card') {
      const wanted = url.searchParams.get('blockId');
      await route.fulfill({ json: CARDS.filter((one) => one.id === wanted).map(blockOf) });
    } else if (url.pathname === `${BASE}/blocks` || url.pathname === `${BASE}/card-previews`) {
      await route.fulfill({ json: [] });
    } else if (url.pathname === `${BASE}/cards`) {
      await route.fulfill({ json: page && page !== '0' ? [] : CARDS.map(cardOf) });
    } else {
      await route.fulfill({ status: 404, json: { detail: 'not found' } });
    }
  });
}

test('a public link: counted and opened, never filtered, its people unknown', async ({ page }) => {
  await serveSharedBoard(page);
  await page.goto(`/shared/${BOARD_ID}?r=tok`);
  await expect(header(page)).toBeVisible();
  await expect(cards(page)).toHaveCount(3);
  await openInsights(page, 'auto');
  await expect(kpi(page, 'total')).toContainText('3');
  await expect(kpi(page, 'unassigned')).toContainText('1');
  await insights(page).getByTestId('insights-scope-all').click();
  await expect(kpi(page, 'total')).toContainText('3');

  // The reader does not know the owner: unknown, not deleted.
  await expect(marks(page, 'insights-workload-bars')).toHaveCount(2);
  await expect(marks(page, 'insights-workload-bars').first()).toHaveAttribute(
    'aria-label',
    /^Unknown user: 2/,
  );
  await expect(insights(page)).not.toContainText('Deleted user');

  // A part's cards are listed and open; the view is not the reader's to filter.
  await marks(page, 'insights-bars').filter({ hasText: 'To do' }).click();
  await expect(drill(page).getByTestId('insights-drill-card')).toHaveText([
    'Write the brief',
    'Send it out',
  ]);
  await expect(drill(page).getByTestId('insights-drill-filter')).toHaveCount(0);
  await drill(page).getByTestId('insights-drill-card').filter({ hasText: 'Send' }).click();
  await expect(cardDialog(page)).toBeVisible();
  await expect(cardDialog(page)).toContainText('Send it out');
  await page.goBack();
  await expect(cardDialog(page)).toHaveCount(0);
  await expect(insights(page)).toHaveCount(0);
  await expect(cards(page)).toHaveCount(3);
});
