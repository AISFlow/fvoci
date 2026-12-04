/** The rows of the table as lists (features/views/table/row-lists.ts). */
import { describe, expect, it } from 'vitest';

import { itemLeftAt } from '$lib/features/views/table/row-lists.ts';

describe('the row a pointer would drop the carried rows above', () => {
  const items = ['a', 'b', 'c', 'd', 'e'];

  it('is the row at the place among those that are not carried', () => {
    expect(itemLeftAt(items, ['b'], 0)).toBe('a');
    expect(itemLeftAt(items, ['b'], 1)).toBe('c');
    expect(itemLeftAt(items, ['a', 'b'], 0)).toBe('c');
    expect(itemLeftAt(items, [], 4)).toBe('e');
  });

  it('is none past the last row that stays: the drop goes at the end', () => {
    expect(itemLeftAt(items, ['e'], 4)).toBeUndefined();
    expect(itemLeftAt(items, items, 0)).toBeUndefined();
    expect(itemLeftAt([], [], 0)).toBeUndefined();
  });

  it('is the row the list left by a filter would give, in a long table with many carried', () => {
    const long = Array.from({ length: 3000 }, (_, at) => `row-${at}`);
    const carried = long.filter((_, at) => at % 15 === 0);
    const left = long.filter((id) => !carried.includes(id));
    for (const index of [0, 1, 499, 1500, left.length - 1, left.length, left.length + 5]) {
      expect(itemLeftAt(long, carried, index)).toBe(left[index]);
    }
  });
});
