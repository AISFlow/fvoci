/**
 * What the windows of long views need of a browser, made by hand for the
 * tests of their classes: frames that come when a test says, observers of
 * sizes that report what a test says, and a box that scrolls.
 */
import { vi } from 'vitest';

/** Frames asked for, which come when `run` says. */
export interface Frames {
  /** Runs every frame asked for so far. */
  run(): void;
  /** How many frames are asked for and not run. */
  waiting(): number;
}

export function fakeFrames(): Frames {
  const waiting = new Map<number, FrameRequestCallback>();
  let next = 1;
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
    const id = next;
    next += 1;
    waiting.set(id, callback);
    return id;
  });
  vi.stubGlobal('cancelAnimationFrame', (id: number) => {
    waiting.delete(id);
  });
  return {
    run() {
      const now = [...waiting.values()];
      waiting.clear();
      for (const callback of now) callback(0);
    },
    waiting: () => waiting.size,
  };
}

/** A ResizeObserver that reports what `resize` says. */
export class FakeResizeObserver {
  static made: FakeResizeObserver[] = [];
  readonly observed = new Set<Element>();
  readonly #callback: ResizeObserverCallback;
  disconnected = false;

  constructor(callback: ResizeObserverCallback) {
    this.#callback = callback;
    FakeResizeObserver.made.push(this);
  }

  observe(target: Element): void {
    this.observed.add(target);
  }

  unobserve(target: Element): void {
    this.observed.delete(target);
  }

  disconnect(): void {
    this.observed.clear();
    this.disconnected = true;
  }

  /** Reports `element` as `height` high, each of them in one call. */
  resize(...sizes: [Element, number][]): void {
    const entries = sizes.map(
      ([target, height]) =>
        ({
          target,
          borderBoxSize: [{ blockSize: height, inlineSize: 200 }],
        }) as unknown as ResizeObserverEntry,
    );
    this.#callback(entries, this);
  }

  /** The observer made that observes `element`. */
  static of(element: Element): FakeResizeObserver {
    const found = FakeResizeObserver.made.find((observer) => observer.observed.has(element));
    if (!found) throw new Error('no observer observes the element');
    return found;
  }
}

/** Puts the fake observer in place of the browser's. */
export function fakeResizeObservers(): void {
  FakeResizeObserver.made = [];
  vi.stubGlobal('ResizeObserver', FakeResizeObserver);
}

/**
 * A box that scrolls, `clientHeight` high, over content `scrollHeight`
 * high; with `whole`, it cuts a scroll down to a whole pixel, as WebKit does.
 */
export function scrollingBox(
  clientHeight: number,
  scrollHeight: number,
  whole = false,
): HTMLElement {
  const box = document.createElement('div');
  let top = 0;
  Object.defineProperties(box, {
    clientHeight: { value: clientHeight },
    scrollHeight: { value: scrollHeight },
    scrollTop: {
      get: () => top,
      set: (value: number) => {
        top = whole ? Math.floor(value) : value;
      },
    },
  });
  return box;
}

/** An element `offsetTop` down its box. */
export function placed(offsetTop: number): HTMLElement {
  const element = document.createElement('div');
  Object.defineProperty(element, 'offsetTop', { value: offsetTop });
  return element;
}
