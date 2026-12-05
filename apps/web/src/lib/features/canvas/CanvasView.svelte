<!--
  The cards of a view laid freely on a plane without edges (canvas.ts), the
  arrows of their card relations drawn between them.

  The plane moves under a finger or the pointer pressed on an empty place,
  and with the wheel; Ctrl or ⌘ with the wheel, two fingers apart or
  together, or the buttons zoom it; "Fit to screen" shows every card. A card
  dragged stays where it is dropped (canvas-state.svelte.ts writes it, undo
  takes it back); one pressed and let go opens. Arrow keys move the card that
  has the focus; Tab to a card out of sight moves the plane to show it. A double
  click on an empty place, or "Add card", makes a card there.
-->
<script lang="ts">
  import PlusIcon from '@lucide/svelte/icons/plus';
  import ScanIcon from '@lucide/svelte/icons/scan';
  import ZoomInIcon from '@lucide/svelte/icons/zoom-in';
  import ZoomOutIcon from '@lucide/svelte/icons/zoom-out';
  import { untrack } from 'svelte';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { propertiesThatMeetFilterGroup } from '$lib/logic/filter.ts';
  import {
    boxOf,
    fitBox,
    panBy,
    Pressed,
    spanOf,
    toPlane,
    wheelFactor,
    zoomAt,
    type Point,
  } from '$lib/logic/viewport.ts';
  import type { BoardView, Card } from '$lib/logic/wire.ts';
  import type { BoardStore } from '$lib/state/board.svelte.ts';
  import { newCardDraft } from '$lib/state/card-drafts.ts';
  import { whileHere } from '$lib/state/here.ts';

  import { CANVAS_ZOOM, CARD_HEIGHT, CARD_WIDTH } from './canvas.ts';
  import { CanvasState } from './canvas-state.svelte.ts';

  /** What every view of a board is given (BoardPage.svelte); a card opens over the canvas. */
  interface Props {
    board: BoardStore;
    view: BoardView;
    /** The cards the view shows: filtered and searched. */
    cards: readonly Card[];
    onOpenCard: (cardId: string) => void;
  }

  let { board, view, cards, onOpenCard }: Props = $props();

  const uid = $props.id();
  const canvas = new CanvasState(() => ({ board, view, cards }));
  let width = $state(0);
  let height = $state(0);
  const shown = $derived(canvas.viewport ?? { x: 0, y: 0, zoom: 1 });

  /** The pointers on the plane, and what the first of them does. */
  const pointers = new Pressed();
  let gesture:
    | { kind: 'pan'; last: Point }
    | { kind: 'card'; cardId: string; from: Point; start: Point; dragging: boolean }
    | { kind: 'pinch'; distance: number }
    | undefined;
  /** A card dropped is not opened by the click that ends the drag. */
  let dropped: string | undefined;

  const STEP = 1.25;
  const KEY_STEP = 16;

  // A view seen for the first time shows all its cards, once the screen is measured.
  $effect(() => {
    if (canvas.viewport !== undefined || width === 0 || height === 0) return;
    untrack(() => {
      fit(false);
    });
  });

  // What was moved is written before the view goes.
  $effect(() => () => {
    if (sightFrame !== undefined) cancelAnimationFrame(sightFrame);
    canvas.close();
  });

  function fit(write = true): void {
    const box = boxOf(canvas.laid.values(), { x: CARD_WIDTH, y: CARD_HEIGHT });
    canvas.look(fitBox(box, width, height, 48, CANVAS_ZOOM), write);
  }

  function zoomBy(factor: number, anchor: Point = { x: width / 2, y: height / 2 }): void {
    canvas.look(zoomAt(shown, factor, anchor, CANVAS_ZOOM));
  }

  function at(event: PointerEvent | MouseEvent | WheelEvent, surface: HTMLElement): Point {
    const rect = surface.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  /** What is under the pointer: the target, unless the surface took the pointer before. */
  function underPointer(event: MouseEvent): Element | null {
    const target = event.target;
    if (target instanceof Element && target !== event.currentTarget) return target;
    return document.elementFromPoint(event.clientX, event.clientY);
  }

  function cardOf(target: EventTarget | null): string | undefined {
    return target instanceof Element
      ? (target.closest<HTMLElement>('[data-canvas-card]')?.dataset.canvasCard ?? undefined)
      : undefined;
  }

  /**
   * The surface takes the pointer once a gesture is under way, not on the press: a capture
   * sends the click that follows to the surface, and a press on a card would not open it.
   */
  function capture(event: PointerEvent): void {
    const surface = event.currentTarget as HTMLElement;
    if (!surface.hasPointerCapture(event.pointerId)) surface.setPointerCapture(event.pointerId);
  }

  function onpointerdown(event: PointerEvent): void {
    if (event.button !== 0 && event.pointerType === 'mouse') return;
    // A drag's click may have gone to the surface that took the pointer: a new press starts over.
    dropped = undefined;
    const surface = event.currentTarget as HTMLElement;
    const point = at(event, surface);
    pointers.set(event.pointerId, point);
    const pair = pointers.pair();
    if (pair) {
      gesture = { kind: 'pinch', distance: spanOf(pair).distance };
      return;
    }
    const cardId = cardOf(event.target);
    const start = cardId ? canvas.laid.get(cardId) : undefined;
    gesture =
      cardId && start
        ? { kind: 'card', cardId, from: point, start, dragging: false }
        : { kind: 'pan', last: point };
  }

  function onpointermove(event: PointerEvent): void {
    if (!pointers.has(event.pointerId) || !gesture) return;
    const point = at(event, event.currentTarget as HTMLElement);
    pointers.set(event.pointerId, point);
    if (gesture.kind === 'pinch') {
      capture(event);
      const pair = pointers.pair();
      if (!pair) return;
      const { distance, middle } = spanOf(pair);
      if (gesture.distance > 0) zoomBy(distance / gesture.distance, middle);
      gesture.distance = distance;
    } else if (gesture.kind === 'pan') {
      capture(event);
      canvas.look(panBy(shown, point.x - gesture.last.x, point.y - gesture.last.y));
      gesture.last = point;
    } else {
      const dx = point.x - gesture.from.x;
      const dy = point.y - gesture.from.y;
      if (!gesture.dragging && Math.hypot(dx, dy) < 4) return;
      capture(event);
      gesture.dragging = true;
      const place = { x: gesture.start.x + dx / shown.zoom, y: gesture.start.y + dy / shown.zoom };
      canvas.preview(gesture.cardId, place);
    }
  }

  function onpointerup(event: PointerEvent): void {
    pointers.delete(event.pointerId);
    const ended = gesture;
    gesture =
      pointers.size > 0 ? { kind: 'pan', last: pointers.first() ?? { x: 0, y: 0 } } : undefined;
    if (ended?.kind !== 'card' || !ended.dragging) return;
    const place = canvas.moves[ended.cardId] ?? ended.start;
    if (event.type === 'pointercancel') {
      canvas.preview(ended.cardId, ended.start);
      return;
    }
    dropped = ended.cardId;
    canvas.move(ended.cardId, place);
  }

  /** The wheel moves the plane; with Ctrl or ⌘ (a touchpad's pinch too) it zooms. */
  function wheel(surface: HTMLElement) {
    const onWheel = (event: WheelEvent): void => {
      event.preventDefault();
      if (event.ctrlKey || event.metaKey) {
        zoomBy(wheelFactor(event.deltaY, event.deltaMode), at(event, surface));
      } else {
        canvas.look(panBy(shown, -event.deltaX, -event.deltaY));
      }
    };
    surface.addEventListener('wheel', onWheel, { passive: false });
    return () => {
      surface.removeEventListener('wheel', onWheel);
    };
  }

  /**
   * A card made at `point` of the plane: it gets what the view's filter asks for, is put
   * there, and opens, for a reader still on this board once both are answered. One who
   * left meanwhile finds it placed all the same, and stays where they went.
   */
  async function addCard(point: Point): Promise<void> {
    // Kept, as the canvas keeps them: the props may name another board once the reader left.
    const on = board;
    const into = view;
    if (!on.board || !on.canEdit) return;
    const properties = propertiesThatMeetFilterGroup(
      into.fields.filter,
      on.board.cardProperties,
      on.workspace.me?.id,
    );
    const card = await whileHere(on, async () => {
      const made = await on.createCard(await newCardDraft(on, into, properties));
      if (made) await canvas.place(made.id, point);
      return made;
    });
    if (card) onOpenCard(card.id);
  }

  function addInSight(): void {
    const middle = toPlane(shown, { x: width / 2, y: height / 2 });
    void addCard({ x: middle.x - CARD_WIDTH / 2, y: middle.y - CARD_HEIGHT / 2 });
  }

  function ondblclick(event: MouseEvent): void {
    const under = underPointer(event);
    if (cardOf(under) || !under?.closest('[data-canvas-plane]')) return;
    const point = toPlane(shown, at(event, event.currentTarget as HTMLElement));
    void addCard({ x: point.x - CARD_WIDTH / 2, y: point.y - CARD_HEIGHT / 2 });
  }

  /**
   * The surface itself never scrolls: the plane moves. Where the browser scrolled it to bring
   * a card into sight (Tab moved the focus there), that becomes a move of the plane and the
   * surface goes back, so that what is drawn from the viewport stays where it is shown.
   */
  function unscroll(surface: HTMLElement): void {
    const { scrollLeft, scrollTop } = surface;
    if (scrollLeft === 0 && scrollTop === 0) return;
    surface.scrollLeft = 0;
    surface.scrollTop = 0;
    canvas.look(panBy(shown, -scrollLeft, -scrollTop));
  }

  /** The frame in which a card the keys focused is brought into sight. */
  let sightFrame: number | undefined;

  /**
   * A card the keys focus is brought into sight once the browser has done what it does: it
   * scrolls the surface only where it can, towards the right and the bottom. A card the
   * pointer pressed is left where it is: it may be about to be dragged.
   */
  function onfocusin(event: FocusEvent): void {
    const cardId = cardOf(event.target);
    if (!cardId || !(event.target instanceof Element) || !event.target.matches(':focus-visible')) {
      return;
    }
    const surface = event.currentTarget as HTMLElement;
    if (sightFrame !== undefined) cancelAnimationFrame(sightFrame);
    sightFrame = requestAnimationFrame(() => {
      sightFrame = undefined;
      keepInSight(surface, cardId);
    });
  }

  /** Room left between a card brought into sight and the edge of the surface. */
  const SIGHT_MARGIN = 16;

  /** Moves the plane the least that shows the whole card, or its start where it is larger. */
  function keepInSight(surface: HTMLElement, cardId: string): void {
    unscroll(surface);
    const place = canvas.laid.get(cardId);
    if (!place) return;
    const along = (start: number, size: number, room: number): number => {
      if (start < SIGHT_MARGIN || size > room - 2 * SIGHT_MARGIN) return SIGHT_MARGIN - start;
      if (start + size > room - SIGHT_MARGIN) return room - SIGHT_MARGIN - start - size;
      return 0;
    };
    const { x, y, zoom } = shown;
    const dx = along(x + place.x * zoom, CARD_WIDTH * zoom, width);
    const dy = along(y + place.y * zoom, CARD_HEIGHT * zoom, height);
    if (dx !== 0 || dy !== 0) canvas.look(panBy(shown, dx, dy));
  }

  function onCardKey(event: KeyboardEvent, cardId: string): void {
    const step = event.shiftKey ? KEY_STEP * 4 : KEY_STEP;
    const moves: Record<string, Point> = {
      ArrowLeft: { x: -step, y: 0 },
      ArrowRight: { x: step, y: 0 },
      ArrowUp: { x: 0, y: -step },
      ArrowDown: { x: 0, y: step },
    };
    const by = moves[event.key];
    const from = canvas.laid.get(cardId);
    if (!by || !from || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    canvas.move(cardId, { x: from.x + by.x, y: from.y + by.y });
  }

  function onCardClick(cardId: string): void {
    if (dropped === cardId) {
      dropped = undefined;
      return;
    }
    onOpenCard(cardId);
  }

  const planeStyle = $derived(
    `transform-origin: 0 0; transform: translate(${String(shown.x)}px, ${String(shown.y)}px) scale(${String(shown.zoom)})`,
  );
  const percent = $derived(Math.round(shown.zoom * 100));
</script>

<div class="relative h-full overflow-hidden" data-testid="canvas">
  <div
    role="application"
    aria-label={m.canvas_picture({ count: cards.length })}
    aria-describedby="{uid}-hint"
    data-testid="canvas-surface"
    data-zoom={shown.zoom}
    class="absolute inset-0 cursor-grab touch-none overflow-hidden select-none active:cursor-grabbing"
    style:background-image="radial-gradient(var(--border) 1px, transparent 1px)"
    style:background-size="{24 * shown.zoom}px {24 * shown.zoom}px"
    style:background-position="{shown.x}px {shown.y}px"
    bind:clientWidth={width}
    bind:clientHeight={height}
    {@attach wheel}
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    onpointercancel={onpointerup}
    {ondblclick}
    onscroll={(event: Event) => {
      unscroll(event.currentTarget as HTMLElement);
    }}
    {onfocusin}
  >
    <div data-canvas-plane class="absolute inset-0"></div>
    <div class="absolute top-0 left-0" style={planeStyle}>
      <svg
        class="pointer-events-none absolute top-0 left-0"
        overflow="visible"
        width="1"
        height="1"
        aria-hidden="true"
      >
        <defs>
          <marker
            id="{uid}-head"
            viewBox="0 0 10 10"
            refX="9"
            refY="5"
            markerWidth="7"
            markerHeight="7"
            orient="auto-start-reverse"
          >
            <path d="M0 0 L10 5 L0 10 z" style:fill="var(--muted-foreground)" />
          </marker>
        </defs>
        {#each canvas.arrows as arrow (arrow.key)}
          <path
            d={arrow.path}
            data-canvas-arrow={arrow.key}
            fill="none"
            style:stroke="var(--muted-foreground)"
            stroke-width={1.5 / shown.zoom}
            marker-end="url(#{uid}-head)"
          />
        {/each}
      </svg>
      {#each cards as card (card.id)}
        {@const place = canvas.laid.get(card.id)}
        {#if place}
          <button
            type="button"
            data-canvas-card={card.id}
            data-testid="canvas-card"
            aria-describedby={board.canEdit ? `${uid}-card-hint` : undefined}
            class="absolute flex items-start gap-2 overflow-hidden rounded-lg border bg-card p-3 text-left text-sm shadow-sm hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
            style:width="{CARD_WIDTH}px"
            style:height="{CARD_HEIGHT}px"
            style:transform="translate({place.x}px, {place.y}px)"
            onclick={() => {
              onCardClick(card.id);
            }}
            onkeydown={(event: KeyboardEvent) => {
              if (board.canEdit) onCardKey(event, card.id);
            }}
          >
            {#if card.fields.icon}<span aria-hidden="true">{card.fields.icon}</span>{/if}
            <span class="line-clamp-2 min-w-0 flex-1 font-medium break-words">
              {card.title || m['KanbanCard.untitled']()}
            </span>
          </button>
        {/if}
      {/each}
    </div>
    {#if cards.length === 0}
      <p
        class="pointer-events-none absolute inset-0 grid place-items-center p-6 text-center text-muted-foreground"
      >
        {m.canvas_empty()}
      </p>
    {/if}
  </div>
  <p id="{uid}-hint" class="sr-only">{board.canEdit ? m.canvas_hint() : m.canvas_view_only()}</p>
  <p id="{uid}-card-hint" class="sr-only">{m.canvas_card_hint()}</p>
  <div
    data-testid="canvas-toolbar"
    style:max-width="calc(100% - 1rem)"
    class="absolute top-2 right-2 flex flex-wrap items-center justify-end gap-1 rounded-lg border bg-background/95 p-1 shadow-sm"
  >
    {#if board.canEdit}
      <IconButton label={m.canvas_add_card()} data-testid="canvas-add-card" onclick={addInSight}>
        <PlusIcon />
      </IconButton>
    {:else}
      <span class="px-2 text-xs text-muted-foreground" data-testid="canvas-view-only">
        {m.canvas_view_only()}
      </span>
    {/if}
    <IconButton
      label={m.canvas_zoom_out()}
      data-testid="canvas-zoom-out"
      onclick={() => {
        zoomBy(1 / STEP);
      }}
    >
      <ZoomOutIcon />
    </IconButton>
    <span
      class="min-w-11 text-center text-xs text-muted-foreground tabular-nums"
      data-testid="canvas-zoom"
      aria-live="polite"
    >
      <span class="sr-only">{m.canvas_zoom_level({ percent })}</span>
      <span aria-hidden="true">{percent}%</span>
    </span>
    <IconButton
      label={m.canvas_zoom_in()}
      data-testid="canvas-zoom-in"
      onclick={() => {
        zoomBy(STEP);
      }}
    >
      <ZoomInIcon />
    </IconButton>
    <IconButton
      label={m.canvas_fit()}
      data-testid="canvas-fit"
      onclick={() => {
        fit();
      }}
    >
      <ScanIcon />
    </IconButton>
  </div>
</div>
