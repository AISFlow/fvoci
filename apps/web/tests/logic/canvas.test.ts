/**
 * The canvas view of a board, without a screen (lib/features/canvas/canvas.ts)
 * and the plane it is on (lib/logic/viewport.ts): what of a stored place is
 * kept, where a card without one goes, what is written of a move, the arrows
 * of card relations, and how the plane pans, zooms and fits.
 */
import { describe, expect, it } from 'vitest';

import {
  CANVAS_COORDINATE_MAX,
  CANVAS_POSITIONS_MAX,
  CANVAS_ZOOM,
  CARD_HEIGHT,
  CARD_WIDTH,
  curve,
  layoutCards,
  mergedPositions,
  placeOf,
  relationArrows,
  slotOf,
  storedPositions,
  storedViewport,
  viewportOf,
} from '$lib/features/canvas/canvas.ts';
import {
  boxOf,
  fitBox,
  HOME_VIEWPORT,
  panBy,
  Pressed,
  type Point,
  toPlane,
  zoomAt,
} from '$lib/logic/viewport.ts';
import { createCard, relationLink, type PropertyTemplate } from '$lib/logic/wire.ts';

describe('the places a canvas keeps', () => {
  it('keeps finite places within bounds and leaves out anything else', () => {
    const stored = {
      a: { x: 10, y: -20.5 },
      b: { x: Number.NaN, y: 0 },
      c: { x: CANVAS_COORDINATE_MAX + 1, y: 0 },
      d: { x: '1', y: 2 },
      e: null,
      f: { x: Number.POSITIVE_INFINITY, y: 0 },
    };
    expect(storedPositions(stored)).toEqual({ a: { x: 10, y: -20.5 } });
    expect(storedPositions([])).toEqual({});
    expect(storedPositions(undefined)).toEqual({});
  });

  it('writes a place whole and within bounds', () => {
    expect(placeOf({ x: 1.6, y: -2.4 })).toEqual({ x: 2, y: -2 });
    expect(placeOf({ x: 5e9, y: -5e9 })).toEqual({
      x: CANVAS_COORDINATE_MAX,
      y: -CANVAS_COORDINATE_MAX,
    });
  });

  it('reads a viewport within the zoom it allows, and home where it says nothing that can be', () => {
    expect(storedViewport({ x: 5, y: 6, zoom: 99 })).toEqual({ x: 5, y: 6, zoom: CANVAS_ZOOM.max });
    expect(storedViewport({ x: 5, y: 6, zoom: 0 })).toEqual({ x: 5, y: 6, zoom: CANVAS_ZOOM.min });
    expect(storedViewport({ x: 'a', y: 6, zoom: 1 })).toEqual(HOME_VIEWPORT);
    expect(storedViewport(undefined)).toEqual(HOME_VIEWPORT);
    expect(viewportOf({ x: 1.4, y: 2.6, zoom: 1.23456 })).toEqual({ x: 1, y: 3, zoom: 1.235 });
  });
});

describe('where the cards of a canvas are drawn', () => {
  const twelve = Array.from({ length: 12 }, (_, at) => `card${String(at)}`);

  it('draws a placed card at its place and the others in the slots of their order', () => {
    const laid = layoutCards(['a', 'b', 'c', 'd', 'e', 'f'], { a: { x: 100, y: 50 } });
    expect(laid.get('a')).toEqual({ x: 100, y: 50 });
    expect(laid.get('b')).toEqual(slotOf(1));
    expect(slotOf(1)).toEqual({ x: CARD_WIDTH + 32, y: 0 });
    // Four to a row: the sixth card is in the second row.
    expect(laid.get('f')).toEqual({ x: CARD_WIDTH + 32, y: CARD_HEIGHT + 32 });
  });

  it('starts the grid at the origin, and draws none not shown', () => {
    const laid = layoutCards(['a', 'b'], { gone: { x: 9, y: 9 } });
    expect(laid.get('a')).toEqual({ x: 0, y: 0 });
    expect(laid.has('gone')).toBe(false);
  });

  it('leaves every other card where it was drawn when the first is moved, and again', () => {
    const before = layoutCards(twelve, {}, twelve);
    const moved = layoutCards(twelve, { card0: { x: 13, y: 9 } }, twelve);
    const again = layoutCards(twelve, { card0: { x: 13, y: 9 }, card5: { x: 900, y: 0 } }, twelve);
    expect(moved.get('card0')).toEqual({ x: 13, y: 9 });
    for (const id of twelve.slice(1)) expect(moved.get(id), id).toEqual(before.get(id));
    for (const id of twelve.filter((id) => id !== 'card0' && id !== 'card5')) {
      expect(again.get(id), id).toEqual(before.get(id));
    }
  });

  it('keeps a card in its slot of the board’s order when a filter hides others', () => {
    const all = layoutCards(twelve, {}, twelve);
    const some = layoutCards(['card9', 'card3'], {}, twelve);
    expect(some.get('card3')).toEqual(all.get('card3'));
    expect(some.get('card9')).toEqual(all.get('card9'));
  });

  it('draws a card the order does not know after all the cards of the board', () => {
    const laid = layoutCards(['new', 'card1'], {}, twelve);
    expect(laid.get('card1')).toEqual(slotOf(1));
    expect(laid.get('new')).toEqual(slotOf(12));
  });
});

describe('what a move writes', () => {
  it('writes the moves over the places stored at the time, keeping places moved by others', () => {
    const merged = mergedPositions(
      { a: { x: 0, y: 0 }, b: { x: 5, y: 5 } },
      { a: { x: 10.4, y: 20.6 } },
      ['a', 'b'],
    );
    expect(merged).toEqual({ a: { x: 10, y: 21 }, b: { x: 5, y: 5 } });
  });

  it('takes a place away where it writes none', () => {
    const merged = mergedPositions(
      { a: { x: 0, y: 0 }, b: { x: 5, y: 5 } },
      { a: null, c: { x: 1, y: 2 } },
      ['a', 'b', 'c'],
    );
    expect(merged).toEqual({ b: { x: 5, y: 5 }, c: { x: 1, y: 2 } });
  });

  it('keeps at most the places a view may hold: those written, then of cards on the board', () => {
    const onBoard = Array.from({ length: CANVAS_POSITIONS_MAX }, (_, at) => `card${String(at)}`);
    const stored: Record<string, Point> = Object.fromEntries([
      ...onBoard.map((id, at): [string, Point] => [id, { x: at, y: 0 }]),
      ['gone', { x: 1, y: 1 }],
    ]);
    // The move of a card that had no place is written last of all: it is kept all the same.
    const merged = mergedPositions(stored, { newest: { x: 7, y: 7 } }, [...onBoard, 'newest']);
    expect(Object.keys(merged)).toHaveLength(CANVAS_POSITIONS_MAX);
    expect(merged.newest).toEqual({ x: 7, y: 7 });
    expect(merged.gone).toBeUndefined();
    expect(Object.keys(merged).filter((id) => id.startsWith('card'))).toHaveLength(
      CANVAS_POSITIONS_MAX - 1,
    );
  });
});

describe('the arrows of card relations', () => {
  const templates: PropertyTemplate[] = [
    { id: 'after', name: 'After', type: 'relation', options: [] },
    { id: 'note', name: 'Note', type: 'text', options: [] },
  ];
  const card = (id: string, properties: Record<string, unknown> = {}) =>
    createCard({ id, type: 'card', fields: { properties } } as never);

  it('draws one arrow from the card named to the card that names it, among cards shown', () => {
    const cards = [
      card('a'),
      card('b', { after: [relationLink('a'), relationLink('a', 'ss'), relationLink('hidden')] }),
      card('c', { note: [relationLink('a')] }),
    ];
    const laid = layoutCards(['a', 'b', 'c'], {});
    const arrows = relationArrows(cards, templates, laid);
    expect(arrows.map((arrow) => arrow.key)).toEqual(['a>b']);
    expect(arrows[0]?.path.startsWith('M')).toBe(true);
  });

  it('bends between the sides that face: right to left, or bottom to top', () => {
    const sideways = curve({ x: 0, y: 0 }, { x: 600, y: 0 });
    expect(sideways.startsWith(`M${String(CARD_WIDTH)} ${String(CARD_HEIGHT / 2)}`)).toBe(true);
    expect(sideways.endsWith(`600 ${String(CARD_HEIGHT / 2)}`)).toBe(true);
    const below = curve({ x: 0, y: 0 }, { x: 0, y: 400 });
    expect(below.startsWith(`M${String(CARD_WIDTH / 2)} ${String(CARD_HEIGHT)}`)).toBe(true);
    expect(below.endsWith(`${String(CARD_WIDTH / 2)} 400`)).toBe(true);
  });
});

describe('the plane', () => {
  it('pans by what the pointer moved, and zooms keeping the point under the pointer', () => {
    const view = panBy(HOME_VIEWPORT, 30, -10);
    expect(view).toEqual({ x: 30, y: -10, zoom: 1 });
    const anchor = { x: 200, y: 150 };
    const before = toPlane(view, anchor);
    const zoomed = zoomAt(view, 2, anchor, CANVAS_ZOOM);
    expect(zoomed.zoom).toBe(2);
    expect(toPlane(zoomed, anchor)).toEqual(before);
    expect(zoomAt(view, 1000, anchor, CANVAS_ZOOM).zoom).toBe(CANVAS_ZOOM.max);
    expect(zoomAt(view, 0, anchor, CANVAS_ZOOM).zoom).toBe(CANVAS_ZOOM.min);
  });

  it('fits a box in the screen, centered, never past the zoom of 1', () => {
    const box = boxOf(
      [
        { x: 0, y: 0 },
        { x: 1000, y: 500 },
      ],
      { x: CARD_WIDTH, y: CARD_HEIGHT },
    );
    const fitted = fitBox(box, 390, 844, 24, CANVAS_ZOOM);
    expect(fitted.zoom).toBeLessThan(1);
    const middle = toPlane(fitted, { x: 195, y: 422 });
    expect(middle.x).toBeCloseTo((1000 + CARD_WIDTH) / 2);
    expect(fitBox(boxOf([{ x: 0, y: 0 }]), 800, 600, 24, CANVAS_ZOOM).zoom).toBe(1);
    expect(fitBox(undefined, 800, 600, 24, CANVAS_ZOOM)).toEqual(HOME_VIEWPORT);
  });

  it('tells one pointer from two', () => {
    const pressed = new Pressed();
    pressed.set(1, { x: 0, y: 0 });
    expect(pressed.pair()).toBeUndefined();
    pressed.set(2, { x: 3, y: 4 });
    expect(pressed.pair()).toEqual([
      { x: 0, y: 0 },
      { x: 3, y: 4 },
    ]);
    pressed.delete(1);
    expect(pressed.first()).toEqual({ x: 3, y: 4 });
    expect(pressed.size).toBe(1);
  });
});
