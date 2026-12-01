/**
 * The window of a long gallery (gallery-window.ts) as the page keeps it: the
 * band of the content in sight, moved every half screen of scrolling
 * (`bandFor`), how the grid is laid out, how high each row was when last
 * drawn, and the cards it must not stop drawing.
 *
 * A row is measured by its first card: the cards of a row are as high as the
 * row. A row that grows or shrinks above what is in sight scrolls the gallery
 * by as much (../window-heights.ts), and no browser is let anchor
 * the scroll as well. A row not drawn yet is taken to be as high as the first
 * row drawn. Another number of columns makes other rows: every row is
 * measured again.
 */
import { untrack } from 'svelte';
import type { Attachment } from 'svelte/attachments';

import { WindowHeights } from '../window-heights.ts';
import { bandFor } from '../table/table-window.ts';

import {
  galleryPieces,
  gridOf,
  WINDOW_FROM,
  type GalleryGrid,
  type GalleryPiece,
} from './gallery-window.ts';

export interface GallerySource {
  /** The cards, in the order the view shows them. */
  ids(): readonly string[];
  /** A tile that adds a card follows them. */
  adds(): boolean;
  /** The card opened now, if one is. */
  opened(): string | undefined;
  /** The card whose menu is open, if one is. */
  menu(): string | undefined;
}

/** How high a row is taken to be until one is drawn: a card with a picture. */
const FIRST_GUESS = 280;
/** What stands for the tile that adds a card where a row is named by its first item. */
const NEW_TILE = ' new';

export class GalleryWindow {
  readonly #source: GallerySource;
  #band = $state.raw<{ from: number; to: number } | undefined>(undefined);
  #grid = $state.raw<GalleryGrid>({ columns: 1, gap: 12, top: 12 });
  #typical = $state(FIRST_GUESS);
  #sized = false;
  /** The card that had the focus last. */
  #focusId = $state<string | undefined>(undefined);
  /**
   * The card opened last, read when the card is closed and the window drawn
   * anew for it: no state of its own, as KanbanColumn keeps it.
   */
  #openedLast: string | undefined;
  #scroller: HTMLElement | undefined;
  #gridElement: HTMLElement | undefined;
  /** The reader is scrolled to the very end. */
  #atEnd = false;
  // The scroll it makes for a row is followed by the scroll event that comes of it.
  readonly #heights = new WindowHeights(
    () => this.#typical,
    () => {
      this.#keepEnd();
    },
  );

  constructor(source: GallerySource) {
    this.#source = source;
  }

  /** The items: the cards, and the tile that adds one. */
  readonly count = $derived.by(() => this.#source.ids().length + (this.#source.adds() ? 1 : 0));
  /** The gallery draws only some of its rows. */
  readonly windowed = $derived.by(() => this.#source.ids().length > WINDOW_FROM);

  readonly pieces: GalleryPiece[] = $derived.by(() => {
    const windowed = this.windowed;
    const ids = this.#source.ids();
    const grid = this.#grid;
    const band = this.#band ?? bandFor(undefined, 0, 0);
    const pin = (cardId: string | undefined): number =>
      cardId === undefined ? -1 : ids.indexOf(cardId);
    // Drawn whole, it lays out by no heights, and follows none.
    const measured = windowed ? this.#heights.reader() : undefined;
    const typical = this.#typical;
    return galleryPieces({
      ...grid,
      count: this.count,
      windowed,
      rowHeight: measured
        ? (row) => measured(ids[row * grid.columns] ?? NEW_TILE) ?? typical
        : () => 0,
      from: band.from,
      to: band.to,
      pins: windowed
        ? [
            pin(this.#focusId),
            pin(this.#source.menu()),
            pin(this.#source.opened() ?? this.#openedLast),
          ]
        : [],
    });
  });

  /**
   * Rows drawn at the end come in at their own height where the blank took
   * them to be another: the box shrinks or grows, a browser cuts the scroll
   * down to what is left, and the anchoring of the rows above would then
   * take the reader away from the end. A reader at the end stays there.
   */
  #keepEnd(): void {
    const scroller = this.#scroller;
    if (this.#atEnd && scroller) scroller.scrollTop = scroller.scrollHeight;
  }

  #follow(scrollTop: number): void {
    this.#band = bandFor(this.#band, scrollTop, this.#scroller?.clientHeight ?? 0);
  }

  /** For `{@attach}` on the box that scrolls. It reads no state where it is made. */
  readonly attach: Attachment<HTMLElement> = (scroller) => {
    this.#scroller = scroller;
    const onScroll = (): void => {
      this.#atEnd = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 1;
      this.#follow(scroller.scrollTop);
    };
    const onFocusIn = (event: FocusEvent): void => {
      const card = event.target instanceof Element ? event.target.closest('[data-card]') : null;
      const cardId = card?.getAttribute('data-card');
      if (cardId) this.#focusId = cardId;
    };
    scroller.addEventListener('scroll', onScroll, { passive: true });
    scroller.addEventListener('focusin', onFocusIn);
    // The box changes size with the pane, and the grid's columns, gap and padding with it.
    const resized =
      typeof ResizeObserver === 'undefined'
        ? undefined
        : new ResizeObserver(() => {
            this.#readGrid();
            onScroll();
          });
    resized?.observe(scroller);
    const unwatch = this.#heights.watch(scroller);
    untrack(onScroll);
    return () => {
      scroller.removeEventListener('scroll', onScroll);
      scroller.removeEventListener('focusin', onFocusIn);
      resized?.disconnect();
      unwatch();
      this.#scroller = undefined;
    };
  };

  /**
   * For `{@attach}` on the grid: how many columns it has, how far apart its
   * rows are. It is read again when the box that scrolls changes size, not
   * when the grid does: the grid grows and shrinks as rows are drawn and
   * measured, and an observer of it would be told so within the observer
   * of the rows, which a browser reports as a loop.
   */
  readonly attachGrid: Attachment<HTMLElement> = (grid) => {
    this.#gridElement = grid;
    untrack(() => {
      this.#readGrid();
    });
    return () => {
      this.#gridElement = undefined;
    };
  };

  #readGrid(): void {
    const grid = this.#gridElement;
    if (!grid) return;
    const next = gridOf(getComputedStyle(grid));
    const now = this.#grid;
    if (next.columns === now.columns && next.gap === now.gap && next.top === now.top) return;
    if (next.columns !== now.columns) this.#heights.clear();
    this.#grid = next;
  }

  /** The card opened last stays drawn once it is closed. */
  keepOpened(cardId: string | undefined): void {
    if (cardId !== undefined) this.#openedLast = cardId;
  }

  /**
   * Measures the row of the `index`th item while it is drawn, by that item
   * (`id`, or none for the tile that adds a card) where it is the first of
   * its row; nothing for the others, nor while the gallery is drawn whole.
   */
  measure(index: number, id: string | undefined): Attachment<HTMLElement> | undefined {
    if (!this.windowed || typeof ResizeObserver === 'undefined') return undefined;
    if (index % this.#grid.columns !== 0) return undefined;
    return (element) => {
      const height = element.getBoundingClientRect().height;
      untrack(() => {
        if (!this.#sized && height > 0) {
          this.#sized = true;
          this.#typical = height;
        }
      });
      return this.#heights.measure(element, id ?? NEW_TILE);
    };
  }

  /** Another view: every row is measured again. */
  reset(): void {
    this.#heights.clear();
    this.#sized = false;
  }
}
