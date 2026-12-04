/**
 * Where a plane without edges is looked at from: the knowledge graph of a
 * workspace and the canvas view of a board are both one. A point of the
 * plane `p` is drawn at `p * zoom + (x, y)` on the screen.
 */

export interface Point {
  readonly x: number;
  readonly y: number;
}

export interface Viewport {
  readonly x: number;
  readonly y: number;
  readonly zoom: number;
}

/** A box of the plane. */
export interface Box {
  readonly minX: number;
  readonly minY: number;
  readonly maxX: number;
  readonly maxY: number;
}

/** How near and how far the plane may be looked at. */
export interface ZoomRange {
  readonly min: number;
  readonly max: number;
}

export const HOME_VIEWPORT: Viewport = { x: 0, y: 0, zoom: 1 };

export function clampZoom(zoom: number, range: ZoomRange): number {
  if (!Number.isFinite(zoom)) return 1;
  return Math.min(range.max, Math.max(range.min, zoom));
}

/** The point of the plane under the point of the screen. */
export function toPlane(view: Viewport, screen: Point): Point {
  return { x: (screen.x - view.x) / view.zoom, y: (screen.y - view.y) / view.zoom };
}

/** The viewport moved by what the pointer moved on the screen. */
export function panBy(view: Viewport, dx: number, dy: number): Viewport {
  return { x: view.x + dx, y: view.y + dy, zoom: view.zoom };
}

/** The viewport zoomed by `factor`, the point of the plane under `anchor` staying there. */
export function zoomAt(view: Viewport, factor: number, anchor: Point, range: ZoomRange): Viewport {
  const zoom = clampZoom(view.zoom * factor, range);
  const at = toPlane(view, anchor);
  return { x: anchor.x - at.x * zoom, y: anchor.y - at.y * zoom, zoom };
}

/** How much a turn of the wheel zooms: a notch of a mouse about 10%, a touchpad's slide less. */
export function wheelFactor(deltaY: number, deltaMode: number): number {
  const pixels = deltaMode === 1 ? deltaY * 16 : deltaMode === 2 ? deltaY * 400 : deltaY;
  return Math.exp(-Math.max(-200, Math.min(200, pixels)) * 0.002);
}

/** The box around the points, each grown by `size` to its right and below. */
export function boxOf(points: Iterable<Point>, size: Point = { x: 0, y: 0 }): Box | undefined {
  let box: Box | undefined;
  for (const { x, y } of points) {
    box = box
      ? {
          minX: Math.min(box.minX, x),
          minY: Math.min(box.minY, y),
          maxX: Math.max(box.maxX, x + size.x),
          maxY: Math.max(box.maxY, y + size.y),
        }
      : { minX: x, minY: y, maxX: x + size.x, maxY: y + size.y };
  }
  return box;
}

/**
 * The viewport that shows the whole box in a screen of `width` by `height`,
 * `padding` left around it, centered; at most at the zoom of 1, so that a
 * few things are not drawn huge.
 */
export function fitBox(
  box: Box | undefined,
  width: number,
  height: number,
  padding: number,
  range: ZoomRange,
): Viewport {
  if (!box || width <= 0 || height <= 0) return HOME_VIEWPORT;
  const boxWidth = Math.max(1, box.maxX - box.minX);
  const boxHeight = Math.max(1, box.maxY - box.minY);
  const room = (side: number) => Math.max(1, side - padding * 2);
  const zoom = clampZoom(Math.min(1, room(width) / boxWidth, room(height) / boxHeight), range);
  return {
    x: width / 2 - ((box.minX + box.maxX) / 2) * zoom,
    y: height / 2 - ((box.minY + box.maxY) / 2) * zoom,
    zoom,
  };
}

/** The pointers pressed on a plane, by their identifiers: one moves it, two pinch it. */
export class Pressed {
  readonly #at = new Map<number, Point>();

  get size(): number {
    return this.#at.size;
  }

  has(pointerId: number): boolean {
    return this.#at.has(pointerId);
  }

  set(pointerId: number, point: Point): void {
    this.#at.set(pointerId, point);
  }

  delete(pointerId: number): void {
    this.#at.delete(pointerId);
  }

  /** The one pressed first that is still down. */
  first(): Point | undefined {
    return this.#at.values().next().value;
  }

  /** The first two, where two are down. */
  pair(): [Point, Point] | undefined {
    const [a, b] = this.#at.values();
    return a && b ? [a, b] : undefined;
  }
}

/** How far apart two points are, and the point between them. */
export function spanOf([a, b]: [Point, Point]): { distance: number; middle: Point } {
  return {
    distance: Math.hypot(a.x - b.x, a.y - b.y),
    middle: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 },
  };
}
