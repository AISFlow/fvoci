/**
 * The day plan as the server computes it (`crates/model/src/trip_geo.rs`):
 * stay lengths, the minutes a leg is short of (`transitConflictMinutes`),
 * opening-hours and reservation warnings, each day's rollup, the offline
 * route estimate and the ripple shift of a day. The screens show what the
 * server sends; the backend in memory answers with these, as the server does.
 */
import { haversineKm } from './trip-polyline.ts';
import type {
  GeoPoint,
  TripBooking,
  TripComputeRouteResponse,
  TripDaySummary,
  TripStop,
  TripTransitMode,
} from './trip-wire.ts';

export const LONG_DRIVE_KM = 400;

/** `HH:MM` as minutes since midnight, or `undefined`. */
export function parseHhmm(text: string | null | undefined): number | undefined {
  if (!text || !/^\d\d:\d\d$/.test(text)) return undefined;
  const hour = Number(text.slice(0, 2));
  const minute = Number(text.slice(3));
  return hour < 24 && minute < 60 ? hour * 60 + minute : undefined;
}

/** Minutes since midnight as `HH:MM`; `undefined` outside the day. */
export function formatHhmm(minutes: number): string | undefined {
  if (!Number.isInteger(minutes) || minutes < 0 || minutes >= 1440) return undefined;
  return `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`;
}

export function stayMinutesOf(
  arrive: string | null | undefined,
  depart: string | null | undefined,
): number | undefined {
  const start = parseHhmm(arrive);
  const end = parseHhmm(depart);
  return start !== undefined && end !== undefined && end >= start ? end - start : undefined;
}

const round1 = (value: number): number => Math.round(value * 10) / 10;

/** The offline estimate of a leg: the straight line, a detour factor and a speed by mode. */
export function estimateRoute(
  origin: GeoPoint,
  destination: GeoPoint,
  mode: TripTransitMode,
): TripComputeRouteResponse {
  if (mode === 'none') {
    return { source: 'haversine_estimate', transitMinutes: 0, distanceKm: 0, routePolyline: null };
  }
  const straight = haversineKm(origin, destination);
  const legs: Record<Exclude<TripTransitMode, 'none'>, readonly [number, number, number]> = {
    drive: [1.28, straight > 80 ? 85 : 60, 0],
    walk: [1.2, 4.8, 0],
    transit: [1.25, 32, 8],
    flight: [1, 750, 45],
    ferry: [1.15, 30, 15],
  };
  const [factor, speed, buffer] = legs[mode];
  const distanceKm = round1(straight * factor);
  const minutes = distanceKm <= 0 ? 0 : (distanceKm / speed) * 60 + buffer;
  return {
    source: 'haversine_estimate',
    transitMinutes: Math.max(0, Math.min(1_000_000, Math.round(minutes))),
    distanceKm,
    routePolyline: null,
  };
}

/** Days from `from` to `to` (both `YYYY-MM-DD`), or `undefined`. */
export function daysBetween(from: string, to: string): number | undefined {
  const a = Date.parse(`${from}T00:00:00Z`);
  const b = Date.parse(`${to}T00:00:00Z`);
  return Number.isFinite(a) && Number.isFinite(b) ? Math.round((b - a) / 86_400_000) : undefined;
}

/** The date `days` after `date` (`YYYY-MM-DD`). */
export function addDays(date: string, days: number): string {
  return new Date(Date.parse(`${date}T00:00:00Z`) + days * 86_400_000).toISOString().slice(0, 10);
}

/** The offset of a named time zone from UTC at noon of `date`, in minutes. */
export function zoneOffsetMinutes(date: string, zone: string): number | undefined {
  try {
    const parts = new Intl.DateTimeFormat('en-US', {
      timeZone: zone,
      timeZoneName: 'longOffset',
    }).formatToParts(Date.parse(`${date}T12:00:00Z`));
    const name = parts.find((part) => part.type === 'timeZoneName')?.value ?? '';
    const match = /GMT(?:([+-])(\d\d):(\d\d))?/.exec(name);
    if (!match) return undefined;
    if (!match[1]) return 0;
    const minutes = Number(match[2]) * 60 + Number(match[3]);
    return match[1] === '-' ? -minutes : minutes;
  } catch {
    return undefined;
  }
}

function tzShiftLabel(date: string, from: string, to: string): string | undefined {
  const a = zoneOffsetMinutes(date, from);
  const b = zoneOffsetMinutes(date, to);
  if (a === undefined || b === undefined || a === b) return undefined;
  const diff = b - a;
  const abs = Math.abs(diff);
  const sign = diff > 0 ? '+' : '-';
  return abs % 60 === 0 ? `${sign}${abs / 60}h` : `${sign}${Math.floor(abs / 60)}h${abs % 60}m`;
}

function hhmmTokens(text: string): number[] {
  return text
    .split(/[^0-9:]/)
    .map(parseHhmm)
    .filter((n): n is number => n !== undefined);
}

/** `09:00-18:00` (or `~`, `–`, `—`) as opening and closing minutes. */
function openWindow(text: string): [number, number] | undefined {
  const [left, right] = text.replace(/[~–—]/g, '-').split('-');
  if (left === undefined || right === undefined) return undefined;
  const open = hhmmTokens(left.trim()).at(-1);
  const close = hhmmTokens(right.trim())[0];
  return open !== undefined && close !== undefined && close > open ? [open, close] : undefined;
}

function hoursWarning(arrive: number | undefined, stop: TripStop): string | null {
  if (arrive === undefined) return null;
  const at = formatHhmm(arrive) ?? '';
  const reserved = parseHhmm(stop.reservationTime);
  if (reserved !== undefined && arrive > reserved) {
    return `arrival ${at} is ${arrive - reserved}m after reservation ${stop.reservationTime ?? ''}`;
  }
  const window = openWindow(stop.openHours);
  if (window && arrive < window[0]) {
    return `arrival ${at} is before opening time ${formatHhmm(window[0]) ?? ''}`;
  }
  if (window && arrive >= window[1]) {
    return `arrival ${at} is at or after closing time ${formatHhmm(window[1]) ?? ''}`;
  }
  return null;
}

/** The provider of the lodging a night of `date` is spent in. */
export function lodgingFor(
  date: string,
  bookings: readonly TripBooking[],
): TripBooking | undefined {
  return bookings.find((b) => {
    if (b.bookingKind !== 'lodging') return false;
    const start = /^\d{4}-\d\d-\d\d/.test(b.startAt) ? b.startAt.slice(0, 10) : undefined;
    const end = /^\d{4}-\d\d-\d\d/.test(b.endAt) ? b.endAt.slice(0, 10) : undefined;
    if (start && end) return date >= start && date < end;
    return start !== undefined && date === start;
  });
}

function waypoint(stop: TripStop): string | undefined {
  if (typeof stop.lat === 'number' && typeof stop.lng === 'number') {
    return `${stop.lat.toFixed(6)},${stop.lng.toFixed(6)}`;
  }
  const label = stop.placeName.trim() || stop.formattedAddress.trim() || stop.title.trim();
  return label || undefined;
}

function encodeComponent(raw: string): string {
  return [...new TextEncoder().encode(raw)]
    .map((byte) => {
      const char = String.fromCharCode(byte);
      if (/[A-Za-z0-9\-_.~,]/.test(char)) return char;
      return byte === 0x20 ? '+' : `%${byte.toString(16).toUpperCase().padStart(2, '0')}`;
    })
    .join('');
}

function multiStopUrl(stops: readonly TripStop[]): string | null {
  const points = stops.map(waypoint).filter((p): p is string => p !== undefined);
  const first = points[0];
  const last = points.at(-1);
  if (points.length < 2 || first === undefined || last === undefined) return null;
  let url = `https://www.google.com/maps/dir/?api=1&origin=${encodeComponent(first)}&destination=${encodeComponent(last)}`;
  if (points.length > 2) {
    url += `&waypoints=${points.slice(1, -1).slice(0, 9).map(encodeComponent).join('%7C')}`;
  }
  return url;
}

/** Orders stops as the server does: by day, then `sortOrder`, then identifier. */
export function compareStops(a: TripStop, b: TripStop): number {
  if (a.dayDate !== b.dayDate) return a.dayDate < b.dayDate ? -1 : 1;
  if (a.sortOrder !== b.sortOrder) return a.sortOrder - b.sortOrder;
  return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

interface DayState {
  prevTz: string | undefined;
}

function enrichDay(
  day: TripStop[],
  state: DayState,
): Omit<TripDaySummary, 'dayDate' | 'dayNumber'> {
  let prevDepart: number | undefined;
  const times: number[] = [];
  let transit = 0;
  let stay = 0;
  let km = 0;
  let shift: string | undefined;
  const date = day[0]?.dayDate ?? '';
  for (const stop of day) {
    stop.stayMinutes = stayMinutesOf(stop.arriveTime, stop.departTime) ?? stop.stayMinutes ?? null;
    const arrive = parseHhmm(stop.arriveTime);
    const depart = parseHhmm(stop.departTime);
    const earliest =
      prevDepart === undefined ? undefined : prevDepart + Math.max(0, stop.transitMinutes ?? 0);
    stop.transitConflictMinutes =
      earliest !== undefined && arrive !== undefined && earliest > arrive
        ? earliest - arrive
        : null;
    stop.hoursOrReservationWarning = hoursWarning(arrive, stop);
    for (const t of [arrive, depart]) if (t !== undefined) times.push(t);
    transit += Math.max(0, stop.transitMinutes ?? 0);
    stay += Math.max(0, stop.stayMinutes ?? 0);
    if (typeof stop.distanceKm === 'number' && stop.distanceKm > 0) km += stop.distanceKm;
    const tz = stop.ianaTz?.trim();
    if (tz) {
      if (state.prevTz && state.prevTz !== tz)
        shift = tzShiftLabel(date, state.prevTz, tz) ?? shift;
      state.prevTz = tz;
    }
    prevDepart = depart ?? arrive;
  }
  const rounded = round1(km);
  return {
    firstStart: times.length ? (formatHhmm(Math.min(...times)) ?? null) : null,
    lastEnd: times.length ? (formatHhmm(Math.max(...times)) ?? null) : null,
    totalTransitMinutes: transit,
    totalStayMinutes: stay,
    totalDistanceKm: rounded,
    stopCount: day.length,
    longDriveDay: rounded >= LONG_DRIVE_KM,
    fuelRecommended: false,
    timezoneShiftLabel: shift ?? null,
    multiStopMapsUrl: multiStopUrl(day),
  };
}

/**
 * Sorts `stops` in place, fills each one's computed fields, and answers the
 * rollup of every day that has a stop, numbered from `startDate` (else from the
 * first day). A day before a long drive (400 km and over) recommends fuel.
 */
export function buildTripDays(
  startDate: string | null | undefined,
  stops: TripStop[],
  bookings: readonly TripBooking[],
): TripDaySummary[] {
  stops.sort(compareStops);
  const anchor = startDate && /^\d{4}-\d\d-\d\d$/.test(startDate) ? startDate : stops[0]?.dayDate;
  const byDay = new Map<string, TripStop[]>();
  for (const stop of stops) byDay.set(stop.dayDate, [...(byDay.get(stop.dayDate) ?? []), stop]);
  const state: DayState = { prevTz: undefined };
  const days = [...byDay].map(([dayDate, day]): TripDaySummary => {
    const delta = anchor ? daysBetween(anchor, dayDate) : undefined;
    return {
      dayDate,
      dayNumber: delta === undefined ? 1 : delta + 1,
      lodgingTitle: lodgingFor(dayDate, bookings)?.provider ?? null,
      ...enrichDay(day, state),
    };
  });
  days.forEach((day, i) => {
    const next = days[i + 1];
    if (next?.longDriveDay && daysBetween(day.dayDate, next.dayDate) === 1)
      day.fuelRecommended = true;
  });
  return days;
}

export type ShiftPlan =
  | {
      ok: true;
      updates: { stopId: string; arriveTime: string | null; departTime: string | null }[];
    }
  | { ok: false; reason: 'stop_not_found' }
  | { ok: false; reason: 'crosses_midnight'; title: string };

/** Moves the stop `fromStopId` and every later stop of its day by `delta` minutes. */
export function planDayShift(
  dayStops: readonly TripStop[],
  fromStopId: string,
  delta: number,
): ShiftPlan {
  const start = dayStops.findIndex((stop) => stop.id === fromStopId);
  if (start === -1) return { ok: false, reason: 'stop_not_found' };
  const updates = [];
  for (const stop of dayStops.slice(start)) {
    const moved: (string | null)[] = [];
    for (const clock of [stop.arriveTime ?? null, stop.departTime ?? null]) {
      const minutes = parseHhmm(clock);
      if (clock === null || minutes === undefined) {
        moved.push(clock);
        continue;
      }
      const shifted = formatHhmm(minutes + delta);
      if (shifted === undefined)
        return { ok: false, reason: 'crosses_midnight', title: stop.title };
      moved.push(shifted);
    }
    updates.push({ stopId: stop.id, arriveTime: moved[0] ?? null, departTime: moved[1] ?? null });
  }
  return { ok: true, updates };
}
