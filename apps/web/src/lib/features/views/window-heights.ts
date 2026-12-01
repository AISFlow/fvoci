/**
 * How high each row of a long table or gallery was when it was last drawn,
 * told by one ResizeObserver over the rows drawn (as `CardHeights` does for
 * a column of a board, kanban/column-window.ts).
 *
 * A row that grows or shrinks above what is in sight moves what is in
 * sight: the box scrolls by as much at once, in the observer, so that
 * nothing seems to move. WebKit cuts a scroll down to a whole pixel, and the
 * rows' heights are not whole: what a scroll could not take is owed to the
 * next, so that the pixels lost do not add up. The window is told of the new heights a frame
 * later: drawn in the observer, the rows it would add or take away would be
 * measured in the same pass, which a browser stops and reports as a loop
 * ("ResizeObserver loop completed with undelivered notifications").
 */
import { createSubscriber } from 'svelte/reactivity';

export class WindowHeights {
  readonly #measured = new Map<string, number>();
  readonly #keys = new Map<Element, string>();
  readonly #guess: () => number;
  readonly #afterShift: (() => void) | undefined;
  /** Tells whoever read `reader` in an effect, a frame after a row was measured anew. */
  readonly #subscribe: () => void;
  #update: (() => void) | undefined;
  #frame = 0;
  /** What the last scroll for a row could not take, less than a pixel. */
  #owed = 0;
  #observer: ResizeObserver | undefined;
  #box: HTMLElement | undefined;

  /** `guess`: how high a row not measured yet is taken to be; `afterShift`: after the box scrolled for a row. */
  constructor(guess: () => number, afterShift?: () => void) {
    this.#guess = guess;
    this.#afterShift = afterShift;
    this.#subscribe = createSubscriber((update) => {
      this.#update = update;
      return () => {
        this.#update = undefined;
      };
    });
  }

  /**
   * How high each row was when last drawn, by its key. Read once where the
   * window is laid out, for all of its rows: whoever reads it in an effect
   * is told of new heights. (Each read in an effect follows the heights
   * anew, so a read for each row would follow them as many times.)
   */
  reader(): (key: string) => number | undefined {
    this.#subscribe();
    return (key) => this.#measured.get(key);
  }

  /** Forgets every height: the rows are of another shape. */
  clear(): void {
    this.#measured.clear();
    this.#changed();
    if (!this.#observer) return;
    for (const element of this.#keys.keys()) {
      this.#observer.unobserve(element);
      this.#observer.observe(element);
    }
  }

  /** Follows the box the rows scroll in. */
  watch(box: HTMLElement): () => void {
    this.#box = box;
    this.#owed = 0;
    return () => {
      this.#observer?.disconnect();
      this.#observer = undefined;
      this.#keys.clear();
      this.#box = undefined;
      if (this.#frame !== 0) cancelAnimationFrame(this.#frame);
      this.#frame = 0;
    };
  }

  /** Measures a row's box while it is drawn. */
  measure(element: HTMLElement, key: string): () => void {
    this.#keys.set(element, key);
    this.#observer ??= new ResizeObserver(this.#onResized);
    this.#observer.observe(element);
    return () => {
      this.#keys.delete(element);
      this.#observer?.unobserve(element);
    };
  }

  readonly #onResized = (entries: readonly ResizeObserverEntry[]): void => {
    const top = this.#box?.scrollTop ?? 0;
    let shift = 0;
    let changed = false;
    for (const entry of entries) {
      const key = this.#keys.get(entry.target);
      const height = entry.borderBoxSize[0]?.blockSize ?? 0;
      if (key === undefined || height === 0) continue;
      const before = this.#measured.get(key) ?? this.#guess();
      if (Math.abs(height - before) < 0.5 && this.#measured.has(key)) continue;
      this.#measured.set(key, height);
      changed = true;
      if (entry.target instanceof HTMLElement && entry.target.offsetTop < top) {
        shift += height - before;
      }
    }
    if (this.#box && shift !== 0) {
      this.#scrollBy(this.#box, shift);
      this.#afterShift?.();
    }
    if (changed) this.#changed();
  };

  #scrollBy(box: HTMLElement, shift: number): void {
    const wanted = box.scrollTop + shift + this.#owed;
    box.scrollTop = wanted;
    // Cut down to a whole pixel, the nearer whole pixel is better.
    if (box.scrollTop < wanted - 0.5) box.scrollTop = Math.round(wanted);
    const off = wanted - box.scrollTop;
    this.#owed = Math.abs(off) < 1 ? off : 0;
  }

  /** Tells the window of new heights in the next frame, once however many come in this one. */
  #changed(): void {
    if (typeof requestAnimationFrame === 'undefined') {
      this.#update?.();
      return;
    }
    if (this.#frame !== 0) return;
    this.#frame = requestAnimationFrame(() => {
      this.#frame = 0;
      this.#update?.();
    });
  }
}
