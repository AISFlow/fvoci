/**
 * The plane of the route map: Web Mercator, as the map apps draw the world, so
 * that a day's route keeps the shape the reader knows. A world point is in
 * `0..1` on both axes (x east, y south); a view is a centre in those units and
 * a scale (pixels per world unit), fitted to the box it is drawn in.
 */
import type { GeoPoint } from './trip-wire.ts';

export interface WorldPoint {
  x: number;
  y: number;
}

export interface MapView {
  center: WorldPoint;
  /** Pixels per world unit: 256·2^zoom in the map apps' terms. */
  scale: number;
}

/** The tightest view: about a street (zoom 17). */
export const MAX_SCALE = 256 * 2 ** 17;
/** The widest view: the whole world in a small box. */
export const MIN_SCALE = 256;
const MAX_LAT = 85.05112878;

/** Where a point lies on the plane. */
export function project(point: GeoPoint): WorldPoint {
  const lat = Math.max(-MAX_LAT, Math.min(MAX_LAT, point.lat));
  const sin = Math.sin((lat * Math.PI) / 180);
  return {
    x: (point.lng + 180) / 360,
    y: 0.5 - Math.log((1 + sin) / (1 - sin)) / (4 * Math.PI),
  };
}

export function clampScale(scale: number): number {
  return Math.max(MIN_SCALE, Math.min(MAX_SCALE, scale));
}

/**
 * The view that shows every point inside `width`×`height` less `padding` at
 * each edge; a single point (or none) is shown close up, at a city's zoom.
 */
export function fitView(
  points: readonly GeoPoint[],
  width: number,
  height: number,
  padding = 32,
): MapView {
  if (points.length === 0) return { center: { x: 0.5, y: 0.5 }, scale: MIN_SCALE };
  const projected = points.map(project);
  const xs = acrossTheDateLine(projected.map((p) => p.x));
  const ys = projected.map((p) => p.y);
  const [minX, maxX] = [Math.min(...xs), Math.max(...xs)];
  const [minY, maxY] = [Math.min(...ys), Math.max(...ys)];
  const center = { x: (minX + maxX) / 2, y: (minY + maxY) / 2 };
  const spanX = maxX - minX;
  const spanY = maxY - minY;
  const roomX = Math.max(1, width - padding * 2);
  const roomY = Math.max(1, height - padding * 2);
  if (spanX === 0 && spanY === 0) return { center, scale: 256 * 2 ** 13 };
  const scale = Math.min(
    spanX > 0 ? roomX / spanX : Infinity,
    spanY > 0 ? roomY / spanY : Infinity,
  );
  return { center, scale: clampScale(scale) };
}

/**
 * The points' x as one run round the world: across the date line (179° and
 * −179° are 2° apart) when that is the shorter way, the west of the widest
 * gap between them moved a world east.
 */
function acrossTheDateLine(xs: readonly number[]): number[] {
  const sorted = [...xs].sort((a, b) => a - b);
  let gap = (sorted[0] ?? 0) + 1 - (sorted.at(-1) ?? 0);
  let cut = -Infinity;
  for (let i = 1; i < sorted.length; i += 1) {
    const between = (sorted[i] ?? 0) - (sorted[i - 1] ?? 0);
    if (between > gap) {
      gap = between;
      cut = sorted[i] ?? 0;
    }
  }
  return xs.map((x) => (x < cut ? x + 1 : x));
}

/** Where a point is drawn in a box of `width`×`height` under `view`. */
export function toScreen(
  point: GeoPoint,
  view: MapView,
  width: number,
  height: number,
): { x: number; y: number } {
  const world = project(point);
  // The copy of the point nearest the middle of the view, the world being round.
  const dx = world.x - view.center.x;
  return {
    x: (dx - Math.round(dx)) * view.scale + width / 2,
    y: (world.y - view.center.y) * view.scale + height / 2,
  };
}

/** The view zoomed by `factor` about the screen point (`x`, `y`) of a box `width`×`height`. */
export function zoomAt(
  view: MapView,
  factor: number,
  x: number,
  y: number,
  width: number,
  height: number,
): MapView {
  const scale = clampScale(view.scale * factor);
  const worldX = view.center.x + (x - width / 2) / view.scale;
  const worldY = view.center.y + (y - height / 2) / view.scale;
  return {
    scale,
    center: {
      x: worldX - (x - width / 2) / scale,
      y: worldY - (y - height / 2) / scale,
    },
  };
}

/** The view moved by a drag of (`dx`, `dy`) pixels. */
export function panBy(view: MapView, dx: number, dy: number): MapView {
  return {
    scale: view.scale,
    center: { x: view.center.x - dx / view.scale, y: view.center.y - dy / view.scale },
  };
}

/** An SVG path through the screen points, one subpath per run of points. */
export function pathOf(points: readonly { x: number; y: number }[]): string {
  return points
    .map((p, i) => `${i === 0 ? 'M' : 'L'}${p.x.toFixed(1)} ${p.y.toFixed(1)}`)
    .join(' ');
}

/** The point halfway along a path of screen points (by length): where a leg's badge goes. */
export function midpointOf(points: readonly { x: number; y: number }[]): { x: number; y: number } {
  const first = points[0];
  if (!first) return { x: 0, y: 0 };
  let total = 0;
  const lengths: number[] = [];
  for (let i = 1; i < points.length; i += 1) {
    const a = points[i - 1] ?? first;
    const b = points[i] ?? first;
    const length = Math.hypot(b.x - a.x, b.y - a.y);
    lengths.push(length);
    total += length;
  }
  let left = total / 2;
  for (let i = 1; i < points.length; i += 1) {
    const length = lengths[i - 1] ?? 0;
    const a = points[i - 1] ?? first;
    const b = points[i] ?? first;
    if (left <= length && length > 0) {
      const f = left / length;
      return { x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f };
    }
    left -= length;
  }
  return points.at(-1) ?? first;
}
