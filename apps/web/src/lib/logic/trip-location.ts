/**
 * Reads a place out of what a reader pastes: a Google Maps or Apple Maps link,
 * a pair of decimal coordinates (`36.1069, -112.1129`), or degrees, minutes and
 * seconds (`36°06'25"N 112°06'46"W`). The same rules as the server's
 * `parseTripLocation` (`crates/model/src/trip_geo/parser.rs`), here so that a
 * paste fills the form at once, offline, and without telling anyone.
 */
import type { TripParsedLocation } from './trip-wire.ts';

type Pair = [number, number];

function validPair(lat: number, lng: number): Pair | undefined {
  return Number.isFinite(lat) &&
    Number.isFinite(lng) &&
    lat >= -90 &&
    lat <= 90 &&
    lng >= -180 &&
    lng <= 180
    ? [lat, lng]
    : undefined;
}

/** The leading number of `text` (digits, `.`, `-`, `+`), as the server cuts it. */
function numberPrefix(text: string): string {
  const end = text.search(/[^0-9.+-]/);
  return end === -1 ? text : text.slice(0, end);
}

/** A number only where the whole text is one (Rust's `parse::<f64>`), not `parseFloat`'s prefix. */
function strictNumber(text: string): number {
  return /^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/.test(text) ? Number(text) : NaN;
}

function percentDecode(input: string): string {
  const bytes: number[] = [];
  const encoder = new TextEncoder();
  for (let i = 0; i < input.length;) {
    const char = input[i] ?? '';
    const hex = input.slice(i + 1, i + 3);
    if (char === '+') {
      bytes.push(0x20);
      i += 1;
    } else if (char === '%' && /^[0-9a-fA-F]{2}$/.test(hex)) {
      bytes.push(parseInt(hex, 16));
      i += 3;
    } else {
      const point = input.codePointAt(i) ?? 0;
      const one = String.fromCodePoint(point);
      bytes.push(...encoder.encode(one));
      i += one.length;
    }
  }
  return new TextDecoder().decode(new Uint8Array(bytes));
}

function queryParam(url: string, key: string): string | undefined {
  const query = url.split('?').slice(1).join('?').split('#')[0];
  if (!query) return undefined;
  for (const pair of query.split('&')) {
    const at = pair.indexOf('=');
    if (at === -1 || pair.slice(0, at) !== key) continue;
    const value = percentDecode(pair.slice(at + 1)).trim();
    if (value) return value;
  }
  return undefined;
}

function latLngCsv(text: string): Pair | undefined {
  const cleaned = text.trim().replace(/^(loc:)+/, '');
  const parts = cleaned.includes(',')
    ? cleaned.split(',').map((part) => part.trim())
    : cleaned.split(/\s+/).filter((part) => part !== '');
  if (parts.length !== 2) return undefined;
  return validPair(strictNumber(parts[0] ?? ''), strictNumber(parts[1] ?? ''));
}

function googlePlaceLabel(url: string): string | undefined {
  const at = url.indexOf('/place/');
  if (at === -1) return undefined;
  const segment = url.slice(at + '/place/'.length).split(/[/?#]/)[0] ?? '';
  const decoded = percentDecode(segment).trim();
  return decoded && !latLngCsv(decoded) ? decoded : undefined;
}

function bangCoords(url: string): Pair | undefined {
  const latAt = url.lastIndexOf('!3d');
  if (latAt === -1) return undefined;
  const after = url.slice(latAt + 3);
  const lngAt = after.indexOf('!4d');
  if (lngAt === -1) return undefined;
  return validPair(
    strictNumber(numberPrefix(after)),
    strictNumber(numberPrefix(after.slice(lngAt + 3))),
  );
}

function atCoords(url: string): Pair | undefined {
  let at = url.indexOf('/@');
  if (at === -1) at = url.indexOf('@');
  if (at === -1) return undefined;
  const parts = url
    .slice(at)
    .replace(/^[/@]+/, '')
    .split(',');
  if (parts.length < 2) return undefined;
  return validPair(
    strictNumber(numberPrefix(parts[0] ?? '')),
    strictNumber(numberPrefix(parts[1] ?? '')),
  );
}

function located(
  pair: Pair,
  label: string | undefined,
  source: TripParsedLocation['source'],
): TripParsedLocation {
  return { lat: pair[0], lng: pair[1], label: label ?? null, source };
}

function googleUrl(url: string): TripParsedLocation | undefined {
  const q = queryParam(url, 'q');
  const label = googlePlaceLabel(url) ?? (q && !latLngCsv(q) ? q : undefined);
  const pair =
    bangCoords(url) ??
    atCoords(url) ??
    ['q', 'll', 'query', 'destination', 'center']
      .map((key) => queryParam(url, key))
      .map((value) => (value ? latLngCsv(value) : undefined))
      .find((found) => found !== undefined);
  return pair ? located(pair, label, 'google_maps_url') : undefined;
}

function appleUrl(url: string): TripParsedLocation | undefined {
  const named = queryParam(url, 'q') ?? queryParam(url, 'address');
  const label = named && !latLngCsv(named) ? named : undefined;
  for (const key of ['ll', 'sll', 'daddr', 'q']) {
    const value = queryParam(url, key);
    const pair = value ? latLngCsv(value) : undefined;
    if (pair) return located(pair, label, 'apple_maps_url');
  }
  return undefined;
}

/** One `D°M'S"H` of `input`: its value, hemisphere and what follows. */
function oneDms(input: string): { value: number; hemi: string; rest: string } | undefined {
  const degAt = input.indexOf('°');
  if (degAt === -1) return undefined;
  const degToken =
    input
      .slice(0, degAt)
      .trim()
      .split(/[^0-9.]/)
      .at(-1) ?? '';
  const deg = strictNumber(degToken);
  if (!Number.isFinite(deg)) return undefined;
  const after = input.slice(degAt + 1);
  const hemiAt = after.search(/[NSEWnsew]/);
  if (hemiAt === -1) return undefined;
  const nums = after
    .slice(0, hemiAt)
    .split(/[^0-9.]/)
    .filter((token) => token !== '')
    .map(strictNumber)
    .filter((n) => Number.isFinite(n));
  const min = nums[0] ?? 0;
  const sec = nums[1] ?? 0;
  if (min >= 60 || sec >= 60) return undefined;
  return {
    value: deg + min / 60 + sec / 3600,
    hemi: (after[hemiAt] ?? '').toUpperCase(),
    rest: after.slice(hemiAt + 1),
  };
}

function dmsPair(text: string): TripParsedLocation | undefined {
  if (!text.includes('°')) return undefined;
  let lat: number | undefined;
  let lng: number | undefined;
  let cursor = text;
  for (let found = oneDms(cursor); found; found = oneDms(cursor)) {
    if ((found.hemi === 'N' || found.hemi === 'S') && lat === undefined) {
      lat = found.hemi === 'S' ? -found.value : found.value;
    } else if ((found.hemi === 'E' || found.hemi === 'W') && lng === undefined) {
      lng = found.hemi === 'W' ? -found.value : found.value;
    } else {
      return undefined;
    }
    cursor = found.rest;
  }
  if (lat === undefined || lng === undefined) return undefined;
  const pair = validPair(lat, lng);
  return pair ? located(pair, undefined, 'dms_coords') : undefined;
}

/** The place in `raw`, or `undefined` when it names none. */
export function parseLocationText(raw: string): TripParsedLocation | undefined {
  const text = raw.trim();
  if (!text) return undefined;
  const lower = text.toLowerCase();
  if (lower.includes('maps.apple.com')) return appleUrl(text);
  if (lower.includes('google.') && (lower.includes('/maps') || lower.includes('maps.google'))) {
    return googleUrl(text);
  }
  const dms = dmsPair(text);
  if (dms) return dms;
  const pair = latLngCsv(text);
  return pair ? located(pair, undefined, 'decimal_coords') : undefined;
}
