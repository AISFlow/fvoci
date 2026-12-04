import { describe, expect, it } from 'vitest';

import { forTrashDays, trashDaysLeft } from '../../src/lib/logic/trash-days.ts';
import { m } from '../../src/lib/i18n/paraglide/messages.js';

const DAY = 24 * 60 * 60 * 1000;
const deletedAt = Date.UTC(2026, 10, 1, 12);

describe('trashDaysLeft', () => {
  it('counts every day kept for one deleted just now', () => {
    expect(trashDaysLeft(deletedAt, 30, deletedAt)).toBe(30);
  });

  it('counts a day begun as a whole one', () => {
    expect(trashDaysLeft(deletedAt, 30, deletedAt + 1)).toBe(30);
    expect(trashDaysLeft(deletedAt, 30, deletedAt + DAY)).toBe(29);
    expect(trashDaysLeft(deletedAt, 30, deletedAt + 29 * DAY + 1)).toBe(1);
  });

  it('is 0 once the time is up, and stays there', () => {
    expect(trashDaysLeft(deletedAt, 30, deletedAt + 30 * DAY)).toBe(0);
    expect(trashDaysLeft(deletedAt, 30, deletedAt + 45 * DAY)).toBe(0);
  });

  it('follows the days the server keeps', () => {
    expect(trashDaysLeft(deletedAt, 7, deletedAt + 2 * DAY)).toBe(5);
  });
});

describe('forTrashDays', () => {
  it('says a single day in the form for one, and every other count with the days', () => {
    const one = (days: number): string =>
      forTrashDays(days, m.wiki_delete_page_alone_one, m.wiki_delete_page_alone, { title: 'Plan' });
    expect(one(1)).toBe('Delete “Plan”? It moves to the trash and can be restored for 1 day.');
    expect(one(30)).toBe('Delete “Plan”? It moves to the trash and can be restored for 30 days.');
    expect(one(0)).toContain('for 0 days.');
  });

  it('passes the other inputs on to both forms', () => {
    const below = (days: number): string =>
      forTrashDays(days, m.wiki_delete_page_below_one, m.wiki_delete_page_below, {
        title: 'Plan',
        count: 3,
      });
    expect(below(1)).toContain('The pages below it (3) go with it.');
    expect(below(1)).toContain('for 1 day.');
    expect(below(7)).toContain('for 7 days.');
  });
});
