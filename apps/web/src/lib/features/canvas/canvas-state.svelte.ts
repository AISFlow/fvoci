/**
 * What a canvas view holds while it is shown: where it is looked at from,
 * the cards moved and not yet written, and where every card is drawn.
 *
 * A move is shown at once and written a moment after the last one
 * (`FLUSH_AFTER`), all moves together as one change of the view, which undo
 * takes back (canvas-writes.ts): over the places the view holds when it is
 * written, so that a card another person moved meanwhile keeps its place.
 * One write is under way at a time; moves made meanwhile wait for it. Where
 * the plane is looked at from is written as it settles, and is no change undo
 * takes back. A reader who may not change the board moves cards and the plane
 * for themselves alone: none of it is written. Nor is the plane of one who
 * has not joined an open board: looking around joins nobody.
 *
 * The board and the view are those the canvas was made for, kept: a write
 * that ends after the canvas is gone still goes to its own view.
 */
import { manualComparator } from '$lib/logic/sort.ts';
import { type Point, type Viewport } from '$lib/logic/viewport.ts';
import type { BoardView, Card } from '$lib/logic/wire.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';

import {
  layoutCards,
  placeOf,
  relationArrows,
  storedPositions,
  storedViewport,
  viewportOf,
  type Arrow,
  type Positions,
} from './canvas.ts';
import { moveCanvasCards } from './canvas-writes.ts';

/** How long after the last move the moves are written. */
export const FLUSH_AFTER = 400;
/** How long after the plane last moved where it is looked at from is written. */
const VIEWPORT_AFTER = 1000;

export interface CanvasSource {
  readonly board: BoardStore;
  readonly view: BoardView;
  readonly cards: readonly Card[];
}

export class CanvasState {
  readonly #source: () => CanvasSource;
  readonly #board: BoardStore;
  readonly #viewId: string;
  /** Where the plane is looked at from; none until the view says, or the screen is measured. */
  viewport = $state<Viewport | undefined>();
  /** Places shown over the view's own: moves not written yet, and a card being dragged. */
  moves = $state.raw<Positions>({});
  #pending: Record<string, Point> = {};
  /** The write under way, if any: the next waits for it. */
  #writing: Promise<void> = Promise.resolve();
  #flushTimer: ReturnType<typeof setTimeout> | undefined;
  #viewportTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(source: () => CanvasSource) {
    this.#source = source;
    const { board, view } = source();
    this.#board = board;
    this.#viewId = view.id;
    const stored = view.fields.canvasViewport;
    if (stored !== undefined) this.viewport = storedViewport(stored);
  }

  /** The board's cards in its own order: a card without a place has the slot of its place in it. */
  readonly #order = $derived.by(() =>
    [...this.#source().board.realCards].sort(manualComparator).map((card) => card.id),
  );

  /** Where each card shown is drawn. */
  readonly laid = $derived.by(() => {
    const { view, cards } = this.#source();
    const places = { ...storedPositions(view.fields.canvasPositions), ...this.moves };
    return layoutCards(
      cards.map((card) => card.id),
      places,
      this.#order,
    );
  });

  readonly arrows: Arrow[] = $derived.by(() => {
    const { board, cards } = this.#source();
    return relationArrows(cards, board.board?.cardProperties ?? [], this.laid);
  });

  get #editable(): boolean {
    return this.#board.canEdit;
  }

  /** Shows the card at `point` while it is dragged; nothing is written. */
  preview(cardId: string, point: Point): void {
    this.moves = { ...this.moves, [cardId]: placeOf(point) };
  }

  /** Puts the card at `point`, to be written with the other moves of the moment. */
  move(cardId: string, point: Point): void {
    const place = placeOf(point);
    this.moves = { ...this.moves, [cardId]: place };
    if (!this.#editable) return;
    this.#pending[cardId] = place;
    clearTimeout(this.#flushTimer);
    this.#flushTimer = setTimeout(() => void this.flush(), FLUSH_AFTER);
  }

  /** Writes the moves not written yet, as one change of the view, once the write under way ends. */
  flush(description = 'moveCanvasCards'): Promise<void> {
    clearTimeout(this.#flushTimer);
    const next = this.#writing.then(() => this.#write(description));
    this.#writing = next.catch(() => undefined);
    return next;
  }

  async #write(description: string): Promise<void> {
    const written = this.#pending;
    if (Object.keys(written).length === 0) return;
    this.#pending = {};
    try {
      // Refused, it is told (performBoardAction): what is shown goes back to what the view holds.
      await moveCanvasCards(this.#board, this.#viewId, written, description);
    } finally {
      // The view holds them now, or took them back: either way they are the view's to show.
      this.moves = Object.fromEntries(
        Object.entries(this.moves).filter(([cardId, place]) => written[cardId] !== place),
      );
    }
  }

  /** Puts a card just made at `point` and writes it at once. */
  async place(cardId: string, point: Point): Promise<void> {
    this.#pending[cardId] = placeOf(point);
    await this.flush('placeCanvasCard');
  }

  /** Whether where the plane is looked at from is written: by who may change the view, once joined. */
  get #looksAreWritten(): boolean {
    return this.#editable && !this.#board.joinsOnWrite;
  }

  /** Looks at the plane from `next`; written once it settles, for a reader who may change the view. */
  look(next: Viewport, write = true): void {
    this.viewport = next;
    if (!write || !this.#looksAreWritten) return;
    clearTimeout(this.#viewportTimer);
    this.#viewportTimer = setTimeout(() => {
      this.#writeViewport();
    }, VIEWPORT_AFTER);
  }

  #writeViewport(): void {
    clearTimeout(this.#viewportTimer);
    this.#viewportTimer = undefined;
    const board = this.#board;
    const shown = this.viewport;
    if (!shown || !this.#looksAreWritten) return;
    const stored = board.view(this.#viewId)?.fields.canvasViewport;
    const next = viewportOf(shown);
    if (stored?.x === next.x && stored.y === next.y && stored.zoom === next.zoom) return;
    // Where one looks from is theirs until it is written: one refused stays on this screen.
    board
      .writeView(
        this.#viewId,
        { updatedFields: { canvasViewport: next } },
        stored
          ? { updatedFields: { canvasViewport: stored } }
          : { deletedFields: ['canvasViewport'] },
      )
      .catch(() => undefined);
  }

  /** Writes what waits, now: the view is left. */
  close(): void {
    if (this.#viewportTimer !== undefined) this.#writeViewport();
    void this.flush();
  }
}
