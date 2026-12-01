import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { WindowHeights } from '$lib/features/views/window-heights.ts';

import { watched } from '../../state/watched.svelte.ts';

import {
  fakeFrames,
  fakeResizeObservers,
  FakeResizeObserver,
  placed,
  scrollingBox,
  type Frames,
} from './window-fakes.ts';

const GUESS = 40;

describe('the heights of the rows of a window', () => {
  let frames: Frames;
  beforeEach(() => {
    frames = fakeFrames();
    fakeResizeObservers();
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('tells whoever reads them of new heights a frame later, once for every row of the frame', () => {
    const heights = new WindowHeights(() => GUESS);
    const box = scrollingBox(400, 4000);
    const unwatch = heights.watch(box);
    const [a, b] = [placed(500), placed(540)];
    heights.measure(a, 'a');
    heights.measure(b, 'b');
    const seen: (number | undefined)[][] = [];
    const stop = watched(() => {
      const read = heights.reader();
      seen.push([read('a'), read('b')]);
    });
    expect(seen).toEqual([[undefined, undefined]]);

    FakeResizeObserver.of(a).resize([a, 50], [b, 60]);
    flushSync();
    expect(seen).toHaveLength(1);
    expect(frames.waiting()).toBe(1);
    frames.run();
    flushSync();
    expect(seen).toEqual([
      [undefined, undefined],
      [50, 60],
    ]);

    // As high as it was: nothing to tell.
    FakeResizeObserver.of(a).resize([a, 50.2]);
    expect(frames.waiting()).toBe(0);
    stop();
    unwatch();
  });

  it('scrolls the box by as much as a row above what is in sight grew, and only for those', () => {
    const afterShift = vi.fn();
    const heights = new WindowHeights(() => GUESS, afterShift);
    const box = scrollingBox(400, 4000);
    box.scrollTop = 1000;
    const unwatch = heights.watch(box);
    const [above, below] = [placed(200), placed(1200)];
    heights.measure(above, 'above');
    heights.measure(below, 'below');

    FakeResizeObserver.of(above).resize([above, 70], [below, 90]);
    expect(box.scrollTop).toBe(1030);
    expect(afterShift).toHaveBeenCalledOnce();
    FakeResizeObserver.of(below).resize([below, 20]);
    expect(box.scrollTop).toBe(1030);
    expect(afterShift).toHaveBeenCalledOnce();
    unwatch();
  });

  it('owes the next scroll what a box that scrolls by whole pixels could not take', () => {
    const heights = new WindowHeights(() => GUESS);
    const box = scrollingBox(400, 4000, true);
    box.scrollTop = 100;
    const unwatch = heights.watch(box);
    const row = placed(0);
    heights.measure(row, 'row');

    FakeResizeObserver.of(row).resize([row, 50.6]);
    // 110.6 to the nearer whole pixel.
    expect(box.scrollTop).toBe(111);
    FakeResizeObserver.of(row).resize([row, 51.4]);
    FakeResizeObserver.of(row).resize([row, 52]);
    // 12 pixels in all, none lost.
    expect(box.scrollTop).toBe(112);
    unwatch();
  });

  it('forgets every height and measures the rows drawn again', () => {
    const heights = new WindowHeights(() => GUESS);
    const unwatch = heights.watch(scrollingBox(400, 4000));
    const row = placed(0);
    const unmeasure = heights.measure(row, 'row');
    const observer = FakeResizeObserver.of(row);
    observer.resize([row, 50]);
    expect(heights.reader()('row')).toBe(50);

    heights.clear();
    expect(heights.reader()('row')).toBeUndefined();
    expect(observer.observed.has(row)).toBe(true);
    unmeasure();
    expect(observer.observed.has(row)).toBe(false);
    unwatch();
  });

  it('lets go of the rows and of the frame it asked for when the box goes', () => {
    const heights = new WindowHeights(() => GUESS);
    const unwatch = heights.watch(scrollingBox(400, 4000));
    const row = placed(0);
    heights.measure(row, 'row');
    const observer = FakeResizeObserver.of(row);
    observer.resize([row, 50]);
    expect(frames.waiting()).toBe(1);

    unwatch();
    expect(observer.disconnected).toBe(true);
    expect(frames.waiting()).toBe(0);
  });
});
