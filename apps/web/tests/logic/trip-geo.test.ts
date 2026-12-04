import { describe, expect, it } from 'vitest';

import {
  fitView,
  midpointOf,
  panBy,
  pathOf,
  project,
  toScreen,
  zoomAt,
} from '../../src/lib/logic/trip-map.ts';
import {
  decodePolyline,
  encodePolyline,
  geodesicPoints,
  haversineKm,
} from '../../src/lib/logic/trip-polyline.ts';

/** The example of Google's encoded polyline format. */
const SAMPLE = '_p~iF~ps|U_ulLnnqC_mqNvxq`@';
const SAMPLE_POINTS = [
  { lat: 38.5, lng: -120.2 },
  { lat: 40.7, lng: -120.95 },
  { lat: 43.252, lng: -126.453 },
];

describe('encoded polylines', () => {
  it('decodes the format example', () => {
    const points = decodePolyline(SAMPLE);
    expect(points).toHaveLength(3);
    points.forEach((point, i) => {
      expect(point.lat).toBeCloseTo(SAMPLE_POINTS[i]?.lat ?? NaN, 5);
      expect(point.lng).toBeCloseTo(SAMPLE_POINTS[i]?.lng ?? NaN, 5);
    });
  });

  it('encodes back to the same text', () => {
    expect(encodePolyline(SAMPLE_POINTS)).toBe(SAMPLE);
  });

  it('reads nothing from an empty or broken line', () => {
    expect(decodePolyline('')).toEqual([]);
    expect(() => decodePolyline('~')).not.toThrow();
  });
});

describe('distances and curves', () => {
  const seoul = { lat: 37.5665, lng: 126.978 };
  const busan = { lat: 35.1796, lng: 129.0756 };

  it('measures the great circle', () => {
    expect(haversineKm(seoul, busan)).toBeGreaterThan(320);
    expect(haversineKm(seoul, busan)).toBeLessThan(330);
    expect(haversineKm(seoul, seoul)).toBe(0);
  });

  it('draws a curve from one place to the other', () => {
    const curve = geodesicPoints(seoul, busan, 8);
    expect(curve.length).toBeGreaterThanOrEqual(2);
    expect(curve[0]?.lat).toBeCloseTo(seoul.lat, 6);
    expect(curve.at(-1)?.lng).toBeCloseTo(busan.lng, 6);
  });
});

describe('the map projection', () => {
  it('puts the null island at the middle of the world square', () => {
    const world = project({ lat: 0, lng: 0 });
    expect(world.x).toBeCloseTo(0.5, 9);
    expect(world.y).toBeCloseTo(0.5, 9);
  });

  it('fits every point inside the padded box', () => {
    const points = [
      { lat: 33.45, lng: 126.57 },
      { lat: 33.25, lng: 126.41 },
      { lat: 33.51, lng: 126.95 },
    ];
    const view = fitView(points, 400, 300, 20);
    for (const point of points) {
      const at = toScreen(point, view, 400, 300);
      expect(at.x).toBeGreaterThanOrEqual(19.9);
      expect(at.x).toBeLessThanOrEqual(380.1);
      expect(at.y).toBeGreaterThanOrEqual(19.9);
      expect(at.y).toBeLessThanOrEqual(280.1);
    }
  });

  it('fits two points across the date line as the 2 degrees between them', () => {
    const points = [
      { lat: -17.7, lng: 179.2 },
      { lat: -13.8, lng: -171.8 },
    ];
    const view = fitView(points, 400, 300, 20);
    const [west, east] = points.map((point) => toScreen(point, view, 400, 300));
    // Fiji's west and Samoa's east: side by side on the screen, not a world apart.
    expect(Math.abs((east?.x ?? 0) - (west?.x ?? 0))).toBeLessThanOrEqual(360);
    for (const at of [west, east]) {
      expect(at?.x).toBeGreaterThanOrEqual(19.9);
      expect(at?.x).toBeLessThanOrEqual(380.1);
    }
    expect(view.scale).toBeGreaterThan(256 * 2 ** 3);
  });

  it('shows one point close up, centered', () => {
    const view = fitView([{ lat: 37.5, lng: 127 }], 300, 300);
    const at = toScreen({ lat: 37.5, lng: 127 }, view, 300, 300);
    expect(at.x).toBeCloseTo(150, 6);
    expect(at.y).toBeCloseTo(150, 6);
  });

  it('keeps the point under the pointer still while zooming', () => {
    const view = fitView(
      [
        { lat: 35, lng: 135 },
        { lat: 36, lng: 136 },
      ],
      500,
      400,
    );
    const place = { lat: 35.3, lng: 135.4 };
    const before = toScreen(place, view, 500, 400);
    const zoomed = zoomAt(view, 2, before.x, before.y, 500, 400);
    const after = toScreen(place, zoomed, 500, 400);
    expect(zoomed.scale).toBeCloseTo(view.scale * 2, 6);
    expect(after.x).toBeCloseTo(before.x, 6);
    expect(after.y).toBeCloseTo(before.y, 6);
  });

  it('moves with a drag', () => {
    const view = fitView(
      [
        { lat: 10, lng: 10 },
        { lat: 11, lng: 11 },
      ],
      200,
      200,
    );
    const place = { lat: 10.5, lng: 10.5 };
    const before = toScreen(place, view, 200, 200);
    const after = toScreen(place, panBy(view, 30, -12), 200, 200);
    expect(after.x - before.x).toBeCloseTo(30, 6);
    expect(after.y - before.y).toBeCloseTo(-12, 6);
  });

  it('draws paths and finds their middle by length', () => {
    expect(
      pathOf([
        { x: 0, y: 0 },
        { x: 10, y: 0 },
      ]),
    ).toBe('M0.0 0.0 L10.0 0.0');
    const middle = midpointOf([
      { x: 0, y: 0 },
      { x: 10, y: 0 },
      { x: 10, y: 30 },
    ]);
    expect(middle.x).toBeCloseTo(10, 6);
    expect(middle.y).toBeCloseTo(10, 6);
  });
});
