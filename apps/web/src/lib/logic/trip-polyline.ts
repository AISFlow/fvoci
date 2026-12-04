/**
 * Google's encoded polyline format (precision 1e5): the shape of a route as the
 * server stores it on a stop (`routePolyline`, the leg that arrives there).
 * Decoding stops at the first broken or truncated value and keeps the points
 * read until then, as the server's decoder does.
 */
import type { GeoPoint } from './trip-wire.ts';

/** One signed value at `bytes[at]`, and where the next begins; `undefined` when cut short. */
function readValue(text: string, at: number): { value: number; next: number } | undefined {
  let result = 0;
  let shift = 0;
  let index = at;
  for (;;) {
    if (index >= text.length) return undefined;
    const byte = text.charCodeAt(index) - 63;
    index += 1;
    if (byte < 0 || byte > 63) return undefined;
    result += (byte & 0x1f) * 2 ** shift;
    shift += 5;
    if (byte < 0x20) break;
    if (shift > 35) return undefined;
  }
  const value = result % 2 === 1 ? -(result + 1) / 2 : result / 2;
  return { value, next: index };
}

/** The points of an encoded polyline, in order. */
export function decodePolyline(encoded: string): GeoPoint[] {
  const points: GeoPoint[] = [];
  let lat = 0;
  let lng = 0;
  let index = 0;
  while (index < encoded.length) {
    const dLat = readValue(encoded, index);
    if (!dLat) break;
    const dLng = readValue(encoded, dLat.next);
    if (!dLng) break;
    lat += dLat.value;
    lng += dLng.value;
    index = dLng.next;
    const point = { lat: lat / 1e5, lng: lng / 1e5 };
    if (Math.abs(point.lat) > 90 || Math.abs(point.lng) > 180) break;
    points.push(point);
  }
  return points;
}

function writeValue(value: number): string {
  let rest = value < 0 ? -value * 2 - 1 : value * 2;
  let out = '';
  while (rest >= 0x20) {
    out += String.fromCharCode((0x20 | (rest & 0x1f)) + 63);
    rest = Math.floor(rest / 32);
  }
  return out + String.fromCharCode(rest + 63);
}

/** Encodes points as a polyline (for tests and the backend in memory). */
export function encodePolyline(points: readonly GeoPoint[]): string {
  let lat = 0;
  let lng = 0;
  let out = '';
  for (const point of points) {
    const nextLat = Math.round(point.lat * 1e5);
    const nextLng = Math.round(point.lng * 1e5);
    out += writeValue(nextLat - lat) + writeValue(nextLng - lng);
    lat = nextLat;
    lng = nextLng;
  }
  return out;
}

const EARTH_RADIUS_KM = 6371.0088;
const radians = (degrees: number): number => (degrees * Math.PI) / 180;

/** Great-circle distance between two points, in kilometres. */
export function haversineKm(origin: GeoPoint, destination: GeoPoint): number {
  const dLat = radians(destination.lat - origin.lat);
  const dLng = radians(destination.lng - origin.lng);
  const a =
    Math.sin(dLat / 2) ** 2 +
    Math.cos(radians(origin.lat)) * Math.cos(radians(destination.lat)) * Math.sin(dLng / 2) ** 2;
  return EARTH_RADIUS_KM * 2 * Math.asin(Math.sqrt(Math.min(1, Math.max(0, a))));
}

/**
 * Points along the great circle from `origin` to `destination` (both ends
 * included): the gentle curve drawn for a leg that has no stored route.
 */
export function geodesicPoints(origin: GeoPoint, destination: GeoPoint, steps = 24): GeoPoint[] {
  const lat1 = radians(origin.lat);
  const lng1 = radians(origin.lng);
  const lat2 = radians(destination.lat);
  const lng2 = radians(destination.lng);
  const d = haversineKm(origin, destination) / EARTH_RADIUS_KM;
  if (d < 1e-6) return [origin, destination];
  const points: GeoPoint[] = [];
  for (let i = 0; i <= steps; i += 1) {
    const f = i / steps;
    const a = Math.sin((1 - f) * d) / Math.sin(d);
    const b = Math.sin(f * d) / Math.sin(d);
    const x = a * Math.cos(lat1) * Math.cos(lng1) + b * Math.cos(lat2) * Math.cos(lng2);
    const y = a * Math.cos(lat1) * Math.sin(lng1) + b * Math.cos(lat2) * Math.sin(lng2);
    const z = a * Math.sin(lat1) + b * Math.sin(lat2);
    points.push({
      lat: (Math.atan2(z, Math.sqrt(x * x + y * y)) * 180) / Math.PI,
      lng: (Math.atan2(y, x) * 180) / Math.PI,
    });
  }
  return points;
}
