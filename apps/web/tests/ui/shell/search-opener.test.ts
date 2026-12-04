/** The shell's opener of the search: what is attached opens, until it is let go. */
import { describe, expect, it, vi } from 'vitest';

import { SearchOpener } from '$lib/features/shell/search-opener.svelte.ts';

describe('the opener of the search', () => {
  it('opens and warms nothing until a search is attached, and nothing once it is let go', () => {
    const opener = new SearchOpener();
    expect(opener.attached).toBe(false);
    expect(opener.open()).toBe(false);
    const search = { open: vi.fn(() => true), warm: vi.fn() };
    const release = opener.attach(search);
    expect(opener.attached).toBe(true);
    const from = document.createElement('button');
    expect(opener.open(from)).toBe(true);
    expect(search.open).toHaveBeenCalledWith(from);
    opener.warm();
    expect(search.warm).toHaveBeenCalledOnce();
    release();
    expect(opener.attached).toBe(false);
    expect(opener.open()).toBe(false);
  });

  it('keeps the search attached last when one let go before it is let go', () => {
    const opener = new SearchOpener();
    const first = { open: vi.fn(() => true), warm: vi.fn() };
    const second = { open: vi.fn(() => true), warm: vi.fn() };
    const releaseFirst = opener.attach(first);
    opener.attach(second);
    releaseFirst();
    opener.open();
    expect(second.open).toHaveBeenCalledOnce();
    expect(first.open).not.toHaveBeenCalled();
  });
});
