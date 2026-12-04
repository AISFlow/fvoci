/**
 * The canvas view of a board: its cards laid freely on a plane without
 * edges. Where each card lies is kept in the view (`canvasPositions`, card
 * by card), and where the plane is looked at from (`canvasViewport`); the
 * server holds both to the bounds below (crates/model/src/view_canvas.rs).
 *
 * A card the view has no place for yet is drawn in a slot of a grid from the
 * origin, the slot of its place in the board's order: that place is drawn and
 * not stored, until the card is moved. A slot is the card's own, so that no
 * card jumps when another one is placed, moved, made, or hidden by a filter.
 */
import { parseRelationValue, type Card, type PropertyTemplate } from '$lib/logic/wire.ts';
import {
  HOME_VIEWPORT,
  clampZoom,
  type Point,
  type Viewport,
  type ZoomRange,
} from '$lib/logic/viewport.ts';

/** The most cards a view keeps a place for, and how far from the middle a place may be. */
export const CANVAS_POSITIONS_MAX = 5000;
export const CANVAS_COORDINATE_MAX = 1_000_000;
export const CANVAS_ZOOM: ZoomRange = { min: 0.1, max: 4 };

/** How large a card is drawn, on the plane. */
export const CARD_WIDTH = 220;
export const CARD_HEIGHT = 76;
/** The room between the cards of the grid. */
const GAP = 32;
const GRID_COLUMNS = 4;

export type Positions = Readonly<Record<string, Point>>;

function isCoordinate(value: unknown): value is number {
  return (
    typeof value === 'number' && Number.isFinite(value) && Math.abs(value) <= CANVAS_COORDINATE_MAX
  );
}

/** A place as it may be stored: whole, finite and within bounds. */
export function placeOf(point: Point): Point {
  const within = (value: number) =>
    Math.round(Math.min(CANVAS_COORDINATE_MAX, Math.max(-CANVAS_COORDINATE_MAX, value)));
  return { x: within(point.x), y: within(point.y) };
}

/** The places a view keeps, of what it stored; what is not a place is left out. */
export function storedPositions(stored: unknown): Record<string, Point> {
  if (typeof stored !== 'object' || stored === null || Array.isArray(stored)) return {};
  const places: Record<string, Point> = {};
  for (const [cardId, value] of Object.entries(stored as Record<string, unknown>)) {
    if (typeof value !== 'object' || value === null) continue;
    const { x, y } = value as Record<string, unknown>;
    if (isCoordinate(x) && isCoordinate(y)) places[cardId] = { x, y };
  }
  return places;
}

/** Where the view was looked at from; home where it says nothing that can be. */
export function storedViewport(stored: unknown): Viewport {
  if (typeof stored !== 'object' || stored === null) return HOME_VIEWPORT;
  const { x, y, zoom } = stored as Record<string, unknown>;
  if (!isCoordinate(x) || !isCoordinate(y) || typeof zoom !== 'number') return HOME_VIEWPORT;
  return { x, y, zoom: clampZoom(zoom, CANVAS_ZOOM) };
}

/** A viewport as it may be stored. */
export function viewportOf(view: Viewport): Viewport {
  const { x, y } = placeOf(view);
  return { x, y, zoom: Math.round(clampZoom(view.zoom, CANVAS_ZOOM) * 1000) / 1000 };
}

/** The slot `index` of the grid of cards without a place: four to a row, from the origin. */
export function slotOf(index: number): Point {
  const column = index % GRID_COLUMNS;
  const row = Math.floor(index / GRID_COLUMNS);
  return { x: column * (CARD_WIDTH + GAP), y: row * (CARD_HEIGHT + GAP) };
}

/**
 * Where each card shown is drawn: at its place, or, where it has none, in
 * the slot of its place in `order`, the board's order of all its cards (a
 * card not in it after them all, in the order shown).
 */
export function layoutCards(
  cardIds: readonly string[],
  places: Positions,
  order: readonly string[] = cardIds,
): Map<string, Point> {
  const slots = new Map(order.map((id, index) => [id, index]));
  const laid = new Map<string, Point>();
  let after = order.length;
  for (const id of cardIds) {
    const place = places[id];
    if (place) {
      laid.set(id, place);
      continue;
    }
    let slot = slots.get(id);
    if (slot === undefined) {
      slot = after;
      after += 1;
    }
    laid.set(id, slotOf(slot));
  }
  return laid;
}

/**
 * The places to store: those stored now, with the ones written over them (a
 * card's place, or none: null takes its place away). Read at the time of
 * writing, so that a move another person made in the meantime to another
 * card is kept. Over the most a view keeps, the places written stay; of the
 * rest, places of cards no longer on the board go first.
 */
export function mergedPositions(
  stored: unknown,
  written: Readonly<Record<string, Point | null>>,
  cardIds: readonly string[],
): Record<string, Point> {
  const merged: Record<string, Point> = {};
  for (const [cardId, point] of Object.entries(storedPositions(stored))) {
    if (!Object.hasOwn(written, cardId)) merged[cardId] = point;
  }
  const placed: string[] = [];
  for (const [cardId, point] of Object.entries(written)) {
    if (!point) continue;
    merged[cardId] = placeOf(point);
    placed.push(cardId);
  }
  const ids = Object.keys(merged);
  if (ids.length <= CANVAS_POSITIONS_MAX) return merged;
  const onBoard = new Set(cardIds);
  const others = ids.filter((id) => !Object.hasOwn(written, id));
  const kept = [
    ...placed,
    ...others.filter((id) => onBoard.has(id)),
    ...others.filter((id) => !onBoard.has(id)),
  ];
  return Object.fromEntries(
    kept.slice(0, CANVAS_POSITIONS_MAX).flatMap((id) => {
      const point = merged[id];
      return point ? [[id, point]] : [];
    }),
  );
}

/** An arrow from one card to another: the card it waits for to the card that waits. */
export interface Arrow {
  readonly key: string;
  readonly from: string;
  readonly to: string;
  readonly path: string;
}

/**
 * The arrows of the card relations among the cards shown: from each card a
 * relation value names to the card that names it, once per pair. Each is a
 * curve from the side of the one to the facing side of the other.
 */
export function relationArrows(
  cards: readonly Card[],
  templates: readonly PropertyTemplate[],
  laid: ReadonlyMap<string, Point>,
): Arrow[] {
  const relations = templates.filter((template) => template.type === 'relation');
  const arrows = new Map<string, Arrow>();
  for (const card of cards) {
    const to = laid.get(card.id);
    if (!to) continue;
    for (const relation of relations) {
      for (const link of parseRelationValue(card.fields.properties[relation.id])) {
        const from = laid.get(link.card);
        const key = `${link.card}>${card.id}`;
        if (!from || link.card === card.id || arrows.has(key)) continue;
        arrows.set(key, { key, from: link.card, to: card.id, path: curve(from, to) });
      }
    }
  }
  return [...arrows.values()];
}

/** The curve from the card at `from` to the card at `to`, between the sides that face. */
export function curve(from: Point, to: Point): string {
  const rightward = to.x >= from.x + CARD_WIDTH / 2;
  const leftward = to.x + CARD_WIDTH / 2 <= from.x;
  if (rightward || leftward) {
    const sx = rightward ? from.x + CARD_WIDTH : from.x;
    const tx = rightward ? to.x : to.x + CARD_WIDTH;
    const sy = from.y + CARD_HEIGHT / 2;
    const ty = to.y + CARD_HEIGHT / 2;
    const bend = Math.max(40, Math.abs(tx - sx) / 2) * (rightward ? 1 : -1);
    return `M${sx} ${sy} C${sx + bend} ${sy} ${tx - bend} ${ty} ${tx} ${ty}`;
  }
  const downward = to.y >= from.y;
  const sx = from.x + CARD_WIDTH / 2;
  const tx = to.x + CARD_WIDTH / 2;
  const sy = downward ? from.y + CARD_HEIGHT : from.y;
  const ty = downward ? to.y : to.y + CARD_HEIGHT;
  const bend = Math.max(30, Math.abs(ty - sy) / 2) * (downward ? 1 : -1);
  return `M${sx} ${sy} C${sx} ${sy + bend} ${tx} ${ty - bend} ${tx} ${ty}`;
}
