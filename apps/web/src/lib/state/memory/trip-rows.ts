/**
 * The rows of a trip in memory, made from what the screens send as the server
 * makes them: each list's defaults, its patches (an absent field kept, `null`
 * clearing the fields that may be empty) and the snapshot with its computed
 * fields (`logic/trip-days.ts`, `logic/trip-settle.ts`).
 */
import { buildTripDays, stayMinutesOf } from '../../logic/trip-days.ts';
import { computeSettlement } from '../../logic/trip-settle.ts';
import type { Container } from '../../logic/wire.ts';
import type {
  TripGeoStatus,
  TripListName,
  TripLists,
  TripSettings,
  TripSnapshot,
} from '../trip-types.ts';

import { fail } from './refuse.ts';

export interface MemoryTripData {
  settings: TripSettings;
  stops: TripLists['stops']['row'][];
  bookings: TripLists['bookings']['row'][];
  travelers: TripLists['travelers']['row'][];
  expenses: TripLists['expenses']['row'][];
  packing: TripLists['packing']['row'][];
  tasks: TripLists['tasks']['row'][];
  contacts: TripLists['contacts']['row'][];
  wishlist: TripLists['wishlist']['row'][];
}

/**
 * A copy of a trip's plan for its copy (`duplicate_trip`): every tab's rows
 * as they are, under the new trip; into someone's own space, with the map
 * service off until its owner turns it on.
 */
export function copiedTrip(
  data: MemoryTripData,
  containerId: string,
  personal: boolean,
): MemoryTripData {
  const copy = structuredClone(data);
  const { settings, ...lists } = copy;
  settings.containerId = containerId;
  if (personal) settings.allowExternalGeo = false;
  for (const rows of Object.values(lists)) for (const row of rows) row.containerId = containerId;
  return copy;
}

export function emptyTrip(containerId: string, now: number, personal: boolean): MemoryTripData {
  return {
    settings: {
      containerId,
      homeCurrency: 'KRW',
      defaultTripCurrency: 'USD',
      exchangeRates: {},
      principles: [],
      allowExternalGeo: !personal,
      shareHideExpenses: false,
      shareHideSensitiveNotes: true,
      startDate: null,
      endDate: null,
      updatedAt: now,
    },
    stops: [],
    bookings: [],
    travelers: [],
    expenses: [],
    packing: [],
    tasks: [],
    contacts: [],
    wishlist: [],
  };
}

/** Fields a `null` in a patch clears; elsewhere `null` leaves the field as it is. */
const CLEARABLE = new Set([
  'lat',
  'lng',
  'googlePlaceId',
  'countryCode',
  'arriveTime',
  'departTime',
  'reservationTime',
  'elevationM',
  'distanceKm',
  'transitMinutes',
  'routePolyline',
  'ianaTz',
  'freeCancelUntil',
  'totalCostMinor',
  'paidByTravelerId',
  'activeFrom',
  'activeUntil',
  'userId',
  'assigneeTravelerId',
  'dueDate',
  'formattedAddress',
  'startDate',
  'endDate',
]);

const DATE = /^\d{4}-\d\d-\d\d$/;
const CLOCK = /^([01]\d|2[0-3]):[0-5]\d$/;
const DATE_TIME = /^\d{4}-\d\d-\d\d(T([01]\d|2[0-3]):[0-5]\d)?$/;

/** Refuses what the server refuses of a row's text, dates and clocks (400). */
function check(row: Record<string, unknown>): void {
  for (const key of ['dayDate', 'expenseDate', 'activeFrom', 'activeUntil', 'dueDate']) {
    const value = row[key];
    if (typeof value === 'string' && !DATE.test(value))
      fail(400, `${key} must be YYYY-MM-DD`, { field: key });
  }
  for (const key of ['arriveTime', 'departTime', 'reservationTime']) {
    const value = row[key];
    if (typeof value === 'string' && !CLOCK.test(value))
      fail(400, `${key} must be HH:MM`, { field: key });
  }
  for (const key of ['startAt', 'endAt', 'freeCancelUntil']) {
    const value = row[key];
    if (typeof value === 'string' && value !== '' && !DATE_TIME.test(value)) {
      fail(400, `${key} must be YYYY-MM-DD or YYYY-MM-DDTHH:MM`, { field: key });
    }
  }
  for (const key of ['title', 'name', 'provider']) {
    if (key in row && typeof row[key] === 'string' && row[key].trim() === '') {
      fail(400, `${key} is required`, { field: key });
    }
  }
}

/** Applies a patch to a row, as the server's `nullable_patch` reads it. */
export function patched<T extends object>(row: T, patch: object): T {
  const next: Record<string, unknown> = { ...(row as Record<string, unknown>) };
  for (const [key, value] of Object.entries(patch)) {
    if (value === undefined) continue;
    if (value === null) {
      if (CLEARABLE.has(key)) next[key] = null;
      continue;
    }
    next[key] = value;
  }
  check(next);
  return next as unknown as T;
}

const LIST_DEFAULTS: Record<TripListName, Record<string, unknown>> = {
  stops: {
    placeName: '',
    formattedAddress: '',
    mapsUrl: '',
    parking: '',
    mealNote: '',
    tipsNote: '',
    gasNote: '',
    openHours: '',
    routeText: '',
    transitMapsUrl: '',
    weatherNote: '',
    weatherUrl: '',
    transitMode: 'drive',
    fileIds: [],
  },
  bookings: {
    codeOrFlightNo: '',
    confirmationNo: '',
    originOrRegion: '',
    destinationOrAddress: '',
    startAt: '',
    endAt: '',
    terminalOrRoom: '',
    baggageNote: '',
    guestsOrDrivers: '',
    policyNote: '',
    currency: '',
    fileIds: [],
  },
  travelers: { role: '' },
  expenses: {
    category: 'other',
    splitMode: 'all_active_on_date',
    notes: '',
    fileIds: [],
    splits: [],
  },
  packing: { category: '', notes: '', packed: false, quantity: 1, scope: 'shared' },
  tasks: { category: '', notes: '', done: false },
  contacts: { roleOrLabel: '', phone: '', email: '', address: '', notes: '', needsInput: false },
  wishlist: { category: 'other', region: '', mapsUrl: '', notes: '' },
};

/** A new row of `list` from its draft: the defaults, the draft, and the next place in order. */
export function newRow<L extends TripListName>(
  list: L,
  draft: TripLists[L]['draft'],
  rows: readonly object[],
  ids: { id: string; containerId: string; now: number },
): TripLists[L]['row'] {
  const last = Math.max(0, ...rows.map((row) => (row as { sortOrder?: number }).sortOrder ?? 0));
  const given = draft as unknown as Record<string, unknown>;
  const row: Record<string, unknown> = {
    ...LIST_DEFAULTS[list],
    ...Object.fromEntries(Object.entries(given).filter(([, v]) => v !== undefined)),
    id: ids.id,
    containerId: ids.containerId,
    createdAt: ids.now,
    updatedAt: ids.now,
  };
  if (list !== 'expenses')
    row.sortOrder = typeof given.sortOrder === 'number' ? given.sortOrder : last + 10;
  if (list === 'expenses') {
    row.splits = (
      (given.splits as
        { travelerId: string; shareMinor?: number; weight?: number }[] | undefined) ?? []
    ).map((split) => ({
      travelerId: split.travelerId,
      shareMinor: split.shareMinor ?? 0,
      weight: split.weight ?? 1,
    }));
  }
  if (list === 'stops')
    row.stayMinutes = stayMinutesOf(row.arriveTime as string, row.departTime as string) ?? null;
  check(row);
  return row as unknown as TripLists[L]['row'];
}

/** The snapshot of a trip: its rows copied, its days and settlement computed. */
export function snapshotOf(
  container: Container,
  trip: MemoryTripData,
  geoStatus: TripGeoStatus,
): TripSnapshot {
  const stops = structuredClone(trip.stops);
  const days = buildTripDays(trip.settings.startDate, stops, trip.bookings);
  const bySort = <T extends { sortOrder: number }>(rows: readonly T[]): T[] =>
    structuredClone([...rows].sort((a, b) => a.sortOrder - b.sortOrder));
  return {
    container: structuredClone(container),
    settings: structuredClone(trip.settings),
    stops,
    days,
    bookings: bySort(trip.bookings),
    travelers: bySort(trip.travelers),
    expenses: structuredClone(trip.expenses),
    packingItems: bySort(trip.packing),
    tasks: bySort(trip.tasks),
    contacts: bySort(trip.contacts),
    wishlist: bySort(trip.wishlist),
    settlement: computeSettlement(trip.settings, trip.travelers, trip.expenses),
    geoStatus,
  };
}
