/** Fetching a page ahead: once while it is on its way or after it came, again after it failed. */
import { describe, expect, it, vi } from 'vitest';

import { warmer } from '../../../src/app/preload.ts';

describe('warming a page', () => {
  it('asks once, however often it is warmed', async () => {
    const board = vi.fn(() => Promise.resolve({}));
    const wiki = vi.fn(() => Promise.resolve({}));
    const warm = warmer({ board, wiki });
    warm('board');
    warm('board');
    await Promise.resolve();
    warm('board');
    expect(board).toHaveBeenCalledOnce();
    expect(wiki).not.toHaveBeenCalled();
    warm('wiki');
    expect(wiki).toHaveBeenCalledOnce();
  });

  it('forgets one that failed, and asks again the next time, quietly', async () => {
    const settled = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));
    const board = vi
      .fn<() => Promise<unknown>>()
      .mockImplementationOnce(() => Promise.reject(new Error('offline')))
      .mockImplementation(() => Promise.resolve({}));
    const warm = warmer({ board });
    warm('board');
    // On its way: nothing more is asked.
    warm('board');
    expect(board).toHaveBeenCalledOnce();
    await settled();
    warm('board');
    expect(board).toHaveBeenCalledTimes(2);
    await settled();
    warm('board');
    expect(board).toHaveBeenCalledTimes(2);
  });
});
