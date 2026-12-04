/**
 * Words and marks of the trip screens: durations, distances, the means of
 * getting somewhere, the kinds of bookings, and what a trip shown carries
 * whether it is the reader's (`TripSnapshot`) or read by its link.
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import type {
  SharedTripSnapshot,
  TripBookingKind,
  TripExpenseCategory,
  TripGeoStatus,
  TripSettlementSummary,
  TripSnapshot,
  TripTransitMode,
} from '$lib/state/trip-types.ts';

/** The tabs of a trip: the plan of the days, bookings, expenses, and what to do before leaving. */
export type TripTabName = 'plan' | 'bookings' | 'expenses' | 'prep';

/** A trip on the screen: the reader's own, or one read by its link (no map service, maybe no sums). */
export type TripShown = Omit<TripSnapshot, 'geoStatus' | 'settlement'> & {
  geoStatus?: TripGeoStatus | undefined;
  settlement?: TripSettlementSummary | null | undefined;
};

export function shownOf(snapshot: TripSnapshot | SharedTripSnapshot): TripShown {
  return snapshot;
}

/** `2시간 15분`, `35분`, `3시간`. */
export function duration(minutes: number): string {
  const whole = Math.max(0, Math.round(minutes));
  const hours = Math.floor(whole / 60);
  const rest = whole % 60;
  if (hours === 0) return m.trip_minutes({ minutes: rest });
  if (rest === 0) return m.trip_hours({ hours });
  return m.trip_hours_minutes({ hours, minutes: rest });
}

/** `42 km`, `1.4 km` under ten. */
export function km(distance: number): string {
  return `${distance < 10 ? String(Math.round(distance * 10) / 10) : String(Math.round(distance))} km`;
}

export const MODE_MARK: Record<TripTransitMode, string> = {
  drive: '🚗',
  walk: '🚶',
  transit: '🚆',
  flight: '✈️',
  ferry: '⛴️',
  none: '·',
};

export function modeName(mode: TripTransitMode): string {
  switch (mode) {
    case 'drive':
      return m.trip_mode_drive();
    case 'walk':
      return m.trip_mode_walk();
    case 'transit':
      return m.trip_mode_transit();
    case 'flight':
      return m.trip_mode_flight();
    case 'ferry':
      return m.trip_mode_ferry();
    case 'none':
      return m.trip_mode_none();
  }
}

export const TRANSIT_MODES: readonly TripTransitMode[] = [
  'drive',
  'walk',
  'transit',
  'flight',
  'ferry',
  'none',
];

export const BOOKING_MARK: Record<TripBookingKind, string> = {
  flight: '✈️',
  rental_car: '🚗',
  lodging: '🏨',
  transit_or_pass: '🎫',
};

export function bookingKindName(kind: TripBookingKind): string {
  switch (kind) {
    case 'flight':
      return m.trip_booking_flight();
    case 'rental_car':
      return m.trip_booking_rental();
    case 'lodging':
      return m.trip_booking_lodging();
    case 'transit_or_pass':
      return m.trip_booking_pass();
    default:
      // A kind this app does not know yet is named as the server names it.
      return String(kind);
  }
}

/** `2027-05-01T10:30` as `5/1 10:30`, a day alone as `5/1`. */
export function wallTime(at: string): string {
  if (!/^\d{4}-\d\d-\d\d/.test(at)) return at;
  const day = `${String(Number(at.slice(5, 7)))}/${String(Number(at.slice(8, 10)))}`;
  return at.length >= 16 ? `${day} ${at.slice(11, 16)}` : day;
}

/** Writes `text` to the clipboard; false where the browser refuses. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** A place found from a pasted link, coordinates, or the map service. */
export interface FoundPlace {
  lat: number;
  lng: number;
  label?: string | undefined;
  googlePlaceId?: string | undefined;
  formattedAddress?: string | undefined;
  countryCode?: string | null | undefined;
  ianaTz?: string | null | undefined;
  openHours?: string | null | undefined;
  mapsUrl?: string | undefined;
}

/** A mark on the route map other than a stop: a lodging, a place of Plan B. */
export interface MapMark {
  id: string;
  lat: number;
  lng: number;
  title: string;
}

/**
 * What of a row's form differs from the row as the form was opened with it: a
 * change sends only that, so what someone else changed meanwhile in a field
 * left alone here is kept. A field absent from the row is as one set to null.
 */
export function changedFields<T extends object>(draft: T, opened: object | undefined): Partial<T> {
  const before = (opened ?? {}) as Record<string, unknown>;
  const same = (a: unknown, b: unknown): boolean =>
    (a ?? null) === (b ?? null) ||
    (typeof a === 'object' && a !== null && JSON.stringify(a) === JSON.stringify(b));
  return Object.fromEntries(
    Object.entries(draft).filter(([key, value]) => !same(value, before[key])),
  ) as Partial<T>;
}

/** The rows that have a place, as marks on the route map. */
export function mapMarks<T extends { id: string; lat?: number | null; lng?: number | null }>(
  rows: readonly T[],
  title: (row: T) => string,
): MapMark[] {
  return rows.flatMap((row) =>
    typeof row.lat === 'number' && typeof row.lng === 'number'
      ? [{ id: row.id, lat: row.lat, lng: row.lng, title: title(row) }]
      : [],
  );
}

export const EXPENSE_CATEGORIES: readonly TripExpenseCategory[] = [
  'lodging',
  'transport',
  'food',
  'tickets',
  'shopping',
  'insurance',
  'other',
];

export function categoryName(category: TripExpenseCategory): string {
  switch (category) {
    case 'lodging':
      return m.trip_cat_lodging();
    case 'transport':
      return m.trip_cat_transport();
    case 'food':
      return m.trip_cat_food();
    case 'tickets':
      return m.trip_cat_tickets();
    case 'shopping':
      return m.trip_cat_shopping();
    case 'insurance':
      return m.trip_cat_insurance();
    case 'other':
      return m.trip_cat_other();
  }
}
