/**
 * Addresses that open a place or a route in a map app: Google Maps and Apple
 * Maps everywhere, Naver Map and Kakao Map for a place in Korea. Each is a
 * plain `https://` link the device hands to the app (or its web page); nothing
 * is fetched from here. And a phone's `tel:`.
 */
import type { TripTransitMode } from './trip-wire.ts';

/** A place a link points at: its coordinates when known, else its name. */
export interface LinkPlace {
  lat?: number | null | undefined;
  lng?: number | null | undefined;
  label?: string | undefined;
  googlePlaceId?: string | null | undefined;
}

const hasCoords = (place: LinkPlace): place is LinkPlace & { lat: number; lng: number } =>
  typeof place.lat === 'number' &&
  typeof place.lng === 'number' &&
  Number.isFinite(place.lat) &&
  Number.isFinite(place.lng);

/** The place as a map app's query: `lat,lng` (six decimals), else its name. */
export function placeQuery(place: LinkPlace): string | undefined {
  if (hasCoords(place)) return `${place.lat.toFixed(6)},${place.lng.toFixed(6)}`;
  const label = place.label?.trim();
  return label ? label : undefined;
}

/** Google's `travelmode` for a leg, or none where Google has no such mode (a flight). */
export function googleTravelMode(mode: TripTransitMode | undefined): string | undefined {
  switch (mode) {
    case 'drive':
      return 'driving';
    case 'walk':
      return 'walking';
    case 'transit':
    case 'ferry':
      return 'transit';
    default:
      return undefined;
  }
}

/**
 * The whole route in Google Maps, through every place in order: the first is
 * the origin, the last the destination, up to nine between as waypoints (all
 * Google takes). Undefined with fewer than two places.
 */
export function googleRouteUrl(
  places: readonly LinkPlace[],
  mode?: TripTransitMode,
): string | undefined {
  const queries = places.map(placeQuery).filter((q): q is string => q !== undefined);
  const origin = queries[0];
  const destination = queries.at(-1);
  if (queries.length < 2 || origin === undefined || destination === undefined) return undefined;
  const params = new URLSearchParams({ api: '1', origin, destination });
  const between = queries.slice(1, -1).slice(0, 9);
  if (between.length > 0) params.set('waypoints', between.join('|'));
  const travel = googleTravelMode(mode);
  if (travel) params.set('travelmode', travel);
  return `https://www.google.com/maps/dir/?${params.toString()}`;
}

/** The place in Google Maps (its own page when the place's Google identifier is known). */
export function googlePlaceUrl(place: LinkPlace): string | undefined {
  const query = placeQuery(place);
  if (!query) return undefined;
  const params = new URLSearchParams({ api: '1', query });
  if (place.googlePlaceId) params.set('query_place_id', place.googlePlaceId);
  return `https://www.google.com/maps/search/?${params.toString()}`;
}

/** Directions to the place in Google Maps, from wherever the reader is. */
export function googleDirectionsUrl(
  place: LinkPlace,
  mode: TripTransitMode = 'drive',
): string | undefined {
  const destination = placeQuery(place);
  if (!destination) return undefined;
  const params = new URLSearchParams({ api: '1', destination });
  const travel = googleTravelMode(mode);
  if (travel) params.set('travelmode', travel);
  return `https://www.google.com/maps/dir/?${params.toString()}`;
}

/** The place in Apple Maps: a pin at its coordinates with its name, or a search for it. */
export function appleMapsUrl(place: LinkPlace): string | undefined {
  const label = place.label?.trim();
  if (hasCoords(place)) {
    const params = new URLSearchParams({ ll: `${place.lat.toFixed(6)},${place.lng.toFixed(6)}` });
    params.set('q', label || `${place.lat.toFixed(6)},${place.lng.toFixed(6)}`);
    return `https://maps.apple.com/?${params.toString()}`;
  }
  return label
    ? `https://maps.apple.com/?${new URLSearchParams({ q: label }).toString()}`
    : undefined;
}

/** The place in Naver Map (a search for its name, or for its coordinates). */
export function naverMapUrl(place: LinkPlace): string | undefined {
  const query = place.label?.trim() || placeQuery(place);
  return query ? `https://map.naver.com/p/search/${encodeURIComponent(query)}` : undefined;
}

/** The place in Kakao Map: a pin at its coordinates (`/link/map`), or a search for its name. */
export function kakaoMapUrl(place: LinkPlace): string | undefined {
  const label = (place.label?.trim() || '').replaceAll(',', ' ');
  if (hasCoords(place)) {
    const name = encodeURIComponent(label || `${place.lat.toFixed(5)},${place.lng.toFixed(5)}`);
    return `https://map.kakao.com/link/map/${name},${place.lat.toFixed(6)},${place.lng.toFixed(6)}`;
  }
  return label ? `https://map.kakao.com/link/search/${encodeURIComponent(label)}` : undefined;
}

/**
 * A `tel:` address for the first number of a phone as typed: its leading `+`
 * and digits, up to what is not part of a number (an extension, `;`, `/`, a
 * second number). None for fewer than three digits (112, 119 and 911 have
 * three) or more than the fifteen of E.164, so that no wrong number is dialled.
 */
export function telUrl(phone: string): string | undefined {
  const run = /\+?\d[\d\s().-]*/.exec(phone)?.[0] ?? '';
  const digits = run.replace(/\D/g, '');
  if (digits.length < 3 || digits.length > 15) return undefined;
  return `tel:${run.startsWith('+') ? '+' : ''}${digits}`;
}

/** Whether a place is in Korea, where Naver Map and Kakao Map are offered too. */
export function isKorea(countryCode: string | null | undefined): boolean {
  return countryCode?.trim().toUpperCase() === 'KR';
}
