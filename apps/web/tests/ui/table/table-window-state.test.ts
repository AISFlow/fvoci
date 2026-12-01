import { flushSync } from 'svelte';
import type * as Reactivity from 'svelte/reactivity';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { RowList } from '$lib/features/views/table/row-lists.ts';
import { TableWindow, type WindowSource } from '$lib/features/views/table/table-window.svelte.ts';
import { WINDOW_FROM, type TableLayout } from '$lib/features/views/table/table-window.ts';

import { watched } from '../../state/watched.svelte.ts';
import {
  fakeFrames,
  fakeResizeObservers,
  FakeResizeObserver,
  placed,
  scrollingBox,
  type Frames,
} from '../views/window-fakes.ts';

/** How many times the heights of the rows were followed. */
const follows = vi.hoisted(() => ({ count: 0 }));
vi.mock('svelte/reactivity', async (importOriginal) => {
  const actual = await importOriginal<typeof Reactivity>();
  return {
    ...actual,
    createSubscriber: (start: Parameters<typeof actual.createSubscriber>[0]) => {
      const subscribe = actual.createSubscriber(start);
      return () => {
        follows.count += 1;
        subscribe();
      };
    },
  };
});

const ids = (count: number): string[] => Array.from({ length: count }, (_, at) => `c${String(at)}`);

/** One group of `count` rows, without a heading. */
function rows(count: number): RowList {
  return {
    id: 'rows',
    group: undefined,
    cards: [],
    rows: ids(count).map((id) => ({ card: { id } })),
    collapsed: false,
  } as unknown as RowList;
}

function source(count: number, overrides: Partial<WindowSource> = {}): WindowSource {
  const lists = [rows(count)];
  return {
    lists: () => lists,
    canAddTo: () => true,
    looseAdd: () => false,
    opened: () => undefined,
    pins: () => [],
    dragged: () => [],
    ...overrides,
  };
}

/** The rows drawn, by their place in the group. */
function drawn(layout: TableLayout): number[] {
  return (layout.lists[0]?.pieces ?? []).flatMap((piece) =>
    piece.kind === 'row' ? [piece.index] : [],
  );
}

describe('the window of a long table, as the page keeps it', () => {
  let frames: Frames;
  beforeEach(() => {
    frames = fakeFrames();
    fakeResizeObservers();
    follows.count = 0;
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('draws every row up to WINDOW_FROM, and measures and follows none', () => {
    const table = new TableWindow(source(WINDOW_FROM));
    const layouts: unknown[] = [];
    const stop = watched(() => {
      layouts.push(table.layout);
    });
    expect(table.windowed).toBe(false);
    expect(drawn(table.layout)).toHaveLength(WINDOW_FROM);
    expect(table.layout.lists[0]?.pieces.some((piece) => piece.kind === 'blank')).toBe(false);
    expect(table.measure('c0')).toBeUndefined();
    expect(layouts).toHaveLength(1);
    expect(follows.count).toBe(0);
    stop();
  });

  it('past WINDOW_FROM draws the rows near what is in sight, and counts every row', () => {
    const table = new TableWindow(source(240));
    expect(table.windowed).toBe(true);
    const shown = drawn(table.layout);
    expect(shown[0]).toBe(0);
    expect(shown.length).toBeLessThan(240);
    const end = table.layout.lists[0]?.pieces.at(-1);
    expect(end).toMatchObject({ kind: 'blank', key: 'end', rows: 240 - shown.length });
    // The heading, 240 rows, the row that adds one, and the totals.
    expect(table.layout.rowCount).toBe(243);
  });

  it('draws the rows a scroll brings in sight, and leaves those it took away', () => {
    const table = new TableWindow(source(240));
    const box = scrollingBox(800, 240 * 37);
    const detach = table.attach(box);
    box.scrollTop = 6000;
    box.dispatchEvent(new Event('scroll'));
    const shown = drawn(table.layout);
    expect(shown).toContain(160);
    expect(shown).not.toContain(0);
    detach?.();
  });

  it('draws the row the focus went into, and the card opened last, wherever they are', () => {
    const table = new TableWindow(source(240));
    table.keepOpened('c200');
    const box = scrollingBox(800, 240 * 37);
    const detach = table.attach(box);
    expect(drawn(table.layout)).toContain(200);

    const row = document.createElement('div');
    row.dataset.card = 'c150';
    const cell = document.createElement('div');
    row.append(cell);
    box.append(row);
    cell.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
    const shown = drawn(table.layout);
    expect(shown).toEqual(expect.arrayContaining([147, 150, 153, 200]));
    detach?.();
  });

  it('follows the heights of its rows once for each layout, and lays out again a frame after one changes', () => {
    const table = new TableWindow(source(240));
    const detach = table.attach(scrollingBox(800, 240 * 37));
    const layouts: unknown[] = [];
    const stop = watched(() => {
      layouts.push(table.layout);
    });
    expect(layouts).toHaveLength(1);
    expect(follows.count).toBe(1);

    const row = placed(37);
    const unmeasure = table.measure('c0')?.(row);
    FakeResizeObserver.of(row).resize([row, 120]);
    frames.run();
    flushSync();
    expect(layouts).toHaveLength(2);
    expect(follows.count).toBe(2);
    if (typeof unmeasure === 'function') unmeasure();
    stop();
    detach?.();
  });
});
