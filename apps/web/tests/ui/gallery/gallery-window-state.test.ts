import { flushSync } from 'svelte';
import type * as Reactivity from 'svelte/reactivity';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  GalleryWindow,
  type GallerySource,
} from '$lib/features/views/gallery/gallery-window.svelte.ts';
import { WINDOW_FROM, type GalleryPiece } from '$lib/features/views/gallery/gallery-window.ts';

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

function source(count: number, overrides: Partial<GallerySource> = {}): GallerySource {
  const ids = Array.from({ length: count }, (_, at) => `c${String(at)}`);
  return {
    ids: () => ids,
    adds: () => true,
    opened: () => undefined,
    menu: () => undefined,
    ...overrides,
  };
}

/** The items drawn, by their place. */
function drawn(pieces: readonly GalleryPiece[]): number[] {
  return pieces.flatMap((piece) => (piece.kind === 'item' ? [piece.index] : []));
}

/** A grid of three columns, 16 pixels apart. */
function threeColumns(): HTMLElement {
  vi.stubGlobal('getComputedStyle', () => ({
    gridTemplateColumns: '224px 224px 224px',
    rowGap: '16px',
    paddingTop: '16px',
  }));
  return document.createElement('div');
}

describe('the window of a long gallery, as the page keeps it', () => {
  let frames: Frames;
  beforeEach(() => {
    frames = fakeFrames();
    fakeResizeObservers();
    follows.count = 0;
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('draws every card and the tile that adds one up to WINDOW_FROM cards, by no heights', () => {
    const gallery = new GalleryWindow(source(WINDOW_FROM));
    const layouts: unknown[] = [];
    const stop = watched(() => {
      layouts.push(gallery.pieces);
    });
    expect(gallery.windowed).toBe(false);
    expect(gallery.count).toBe(WINDOW_FROM + 1);
    expect(drawn(gallery.pieces)).toHaveLength(WINDOW_FROM + 1);
    expect(gallery.measure(0, 'c0')).toBeUndefined();
    expect(layouts).toHaveLength(1);
    expect(follows.count).toBe(0);
    stop();
  });

  it('past WINDOW_FROM draws whole rows of its grid near what is in sight', () => {
    const gallery = new GalleryWindow(source(300));
    const box = scrollingBox(800, 100 * 296);
    const detach = gallery.attach(box);
    const detachGrid = gallery.attachGrid(threeColumns());
    const shown = drawn(gallery.pieces);
    expect(gallery.windowed).toBe(true);
    expect(shown[0]).toBe(0);
    expect(shown.length % 3).toBe(0);
    expect(shown.length).toBeLessThan(301);
    expect(gallery.pieces.at(-1)).toMatchObject({ kind: 'blank', key: 'end' });
    // Only the first card of a row measures it.
    expect(gallery.measure(1, 'c1')).toBeUndefined();
    expect(gallery.measure(3, 'c3')).toBeTypeOf('function');
    detachGrid?.();
    detach?.();
  });

  it('draws the rows of the card whose menu is open and of the card opened last', () => {
    const gallery = new GalleryWindow(source(300, { menu: () => 'c250' }));
    gallery.keepOpened('c200');
    const detach = gallery.attach(scrollingBox(800, 100 * 296));
    const detachGrid = gallery.attachGrid(threeColumns());
    expect(drawn(gallery.pieces)).toEqual(expect.arrayContaining([198, 199, 200, 249, 250, 251]));
    detachGrid?.();
    detach?.();
  });

  it('follows the heights of its rows once for each layout, and lays out again a frame after one changes', () => {
    const gallery = new GalleryWindow(source(300));
    const detach = gallery.attach(scrollingBox(800, 300 * 296));
    const layouts: unknown[] = [];
    const stop = watched(() => {
      layouts.push(gallery.pieces);
    });
    expect(layouts).toHaveLength(1);
    expect(follows.count).toBe(1);

    const tile = placed(12);
    const unmeasure = gallery.measure(0, 'c0')?.(tile);
    FakeResizeObserver.of(tile).resize([tile, 400]);
    frames.run();
    flushSync();
    expect(layouts).toHaveLength(2);
    expect(follows.count).toBe(2);
    if (typeof unmeasure === 'function') unmeasure();
    stop();
    detach?.();
  });
});
