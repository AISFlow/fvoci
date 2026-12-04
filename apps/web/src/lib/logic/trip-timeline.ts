/**
 * What a day of a trip shows, made from its stops and the trip's bookings:
 * the flights, the pick-up and the return of a rental car and the passes at
 * their times among the stops, the checkout of a lodging at the top of its
 * day, and the lodging of the night at the bottom. Also the trip's sums for
 * the bar over its tabs (nights and days, distance, readiness).
 *
 * Bookings carry wall-clock times (`YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`), read
 * as text: never through `Date`, which would put them in a time zone.
 */
import { addDays, daysBetween } from './trip-days.ts';
import type { LinkPlace } from './trip-links.ts';
import { currencyExponent } from './trip-settle.ts';
import type {
  GeoPoint,
  TripBooking,
  TripDaySummary,
  TripPackingItem,
  TripSettings,
  TripStop,
  TripTask,
  TripTransitMode,
} from './trip-wire.ts';

export type DayItem =
  | { readonly kind: 'stop'; readonly stop: TripStop; readonly number: number }
  | {
      readonly kind: 'flight' | 'pickup' | 'return' | 'pass' | 'checkout';
      readonly booking: TripBooking;
      readonly at: string | undefined;
    }
  | { readonly kind: 'lodging'; readonly booking: TripBooking };

/** The day of a booking's time (`YYYY-MM-DD`), or undefined for none. */
export function dayOf(at: string): string | undefined {
  return /^\d{4}-\d\d-\d\d/.test(at) ? at.slice(0, 10) : undefined;
}

/** The clock of a booking's time (`HH:MM`), or undefined for a day alone. */
export function clockOf(at: string): string | undefined {
  return /^\d{4}-\d\d-\d\dT\d\d:\d\d/.test(at) ? at.slice(11, 16) : undefined;
}

/** The banners a booking puts on `day`, each with the clock it is at. */
function bannersOn(day: string, booking: TripBooking): DayItem[] {
  const starts = dayOf(booking.startAt) === day;
  const ends = dayOf(booking.endAt) === day;
  switch (booking.bookingKind) {
    case 'flight':
      return starts ? [{ kind: 'flight', booking, at: clockOf(booking.startAt) }] : [];
    case 'rental_car':
      return [
        ...(starts ? [{ kind: 'pickup', booking, at: clockOf(booking.startAt) } as const] : []),
        ...(ends ? [{ kind: 'return', booking, at: clockOf(booking.endAt) } as const] : []),
      ];
    case 'transit_or_pass':
      return starts ? [{ kind: 'pass', booking, at: clockOf(booking.startAt) }] : [];
    case 'lodging':
      return ends && !starts ? [{ kind: 'checkout', booking, at: clockOf(booking.endAt) }] : [];
    default:
      // A kind this app does not know yet (a newer server's) puts nothing on the days.
      return [];
  }
}

/**
 * Where a booking's banner points: a rental car's pick-up at its origin and its
 * return at its destination (each at the other where only one is named), a
 * lodging at its address. A booking has one place on the map, of its
 * destination where one is named (as the server's exports pair them), so the
 * other end of a one-way rental is found by its name alone.
 */
export function bannerPlace(
  kind: DayItem['kind'],
  booking: TripBooking,
): { address: string; place: LinkPlace } {
  const origin = booking.originOrRegion.trim();
  const destination = booking.destinationOrAddress.trim();
  const address =
    kind === 'pickup'
      ? origin || destination
      : kind === 'return'
        ? destination || origin
        : destination;
  const pinned = (kind !== 'pickup' && kind !== 'return') || address === (destination || origin);
  return {
    address,
    place: pinned
      ? {
          lat: booking.lat,
          lng: booking.lng,
          label: address || booking.provider,
          googlePlaceId: booking.googlePlaceId ?? undefined,
        }
      : { label: address },
  };
}

/** The stops of a day in their order (`sortOrder`, then their ids). */
export function dayStops(day: string, stops: readonly TripStop[]): TripStop[] {
  return stops
    .filter((stop) => stop.dayDate === day)
    .sort((a, b) => a.sortOrder - b.sortOrder || a.id.localeCompare(b.id));
}

/**
 * A stop moved past its neighbour on its day (`step` before or after it), as the
 * orders to save, `[stop id, sortOrder]`; none at either end of the day. The two
 * trade orders where that leaves every other stop in its place; where it does
 * not (stops of one order), the day is numbered afresh in tens, so that only the
 * two change places.
 */
export function swapped(
  stops: readonly TripStop[],
  stop: TripStop,
  step: -1 | 1,
): [string, number][] | undefined {
  const day = dayStops(stop.dayDate, stops);
  const at = day.findIndex((one) => one.id === stop.id);
  const other = day[at + step];
  if (!other) return undefined;
  const order = day.map((one, index) => (index === at ? other : index === at + step ? stop : one));
  const traded = order.map((one) =>
    one === stop ? other.sortOrder : one === other ? stop.sortOrder : one.sortOrder,
  );
  const rising = traded.every((value, index) => index === 0 || value > (traded[index - 1] ?? 0));
  const orders = rising ? traded : order.map((_, index) => (index + 1) * 10);
  return order.flatMap((one, index): [string, number][] => {
    const sortOrder = orders[index] ?? one.sortOrder;
    return sortOrder === one.sortOrder ? [] : [[one.id, sortOrder]];
  });
}

/**
 * The numbers of a trip's days, as the server numbers them (`dayNumber`): from
 * its start date, else from the first day of the plan, a stop's or (where a
 * booking comes before every stop) a booking's, so that with no start date no
 * day of the plan is numbered 0 or less. A start date that is set is the first
 * day whatever comes before it: a flight the night before is Day 0, as a stop
 * there always was. A day after days left out (no end date, or past the days
 * filled in) keeps its place: May 3 is Day 3 of a trip from May 1, with or
 * without May 2 listed.
 */
export function dayNumbering(
  settings: Pick<TripSettings, 'startDate'>,
  stops: readonly Pick<TripStop, 'dayDate'>[],
  bookings: readonly TripBooking[] = [],
): (day: string) => number {
  const { startDate } = settings;
  const anchor =
    startDate && /^\d{4}-\d\d-\d\d$/.test(startDate)
      ? startDate
      : [...stops.map((stop) => stop.dayDate), ...bookings.flatMap(bookingDays)].sort()[0];
  return (day) => (anchor === undefined ? 1 : (daysBetween(anchor, day) ?? 0) + 1);
}

/** A leg whose route was asked for: its stop, the stop before it, their places, the way. */
export interface AskedLeg {
  readonly stopId: string;
  readonly previousId: string;
  readonly from: GeoPoint;
  readonly to: GeoPoint;
  readonly mode: TripTransitMode;
}

/**
 * Whether a leg is still the one its route was asked for: the same two stops
 * one after the other on a day, at the same places, by the same way. If not,
 * the route that comes is of a leg no longer there.
 */
export function legUnchanged(stops: readonly TripStop[], leg: AskedLeg): boolean {
  const at = (stop: TripStop, point: GeoPoint): boolean =>
    stop.lat === point.lat && stop.lng === point.lng;
  const stop = stops.find((one) => one.id === leg.stopId);
  if (stop?.transitMode !== leg.mode || !at(stop, leg.to)) return false;
  const day = dayStops(stop.dayDate, stops);
  const previous = day[day.indexOf(stop) - 1];
  return previous?.id === leg.previousId && at(previous, leg.from);
}

/** Whether a stop has a measured leg kept: a route, a distance or a time. */
function measured(stop: TripStop): boolean {
  return (
    Boolean(stop.routePolyline) ||
    typeof stop.distanceKm === 'number' ||
    typeof stop.transitMinutes === 'number'
  );
}

/** Every stop's leg in `stops`: the stop before it on its day, both places, the way. */
function legsOf(stops: readonly TripStop[]): Map<string, string> {
  const legs = new Map<string, string>();
  for (const date of new Set(stops.map((stop) => stop.dayDate))) {
    const day = dayStops(date, stops);
    day.forEach((stop, index) => {
      const previous = day[index - 1];
      const parts = [previous?.id, previous?.lat, previous?.lng, stop.lat, stop.lng];
      legs.set(stop.id, [...parts, stop.transitMode].join('|'));
    });
  }
  return legs;
}

/**
 * The stops whose measured leg (route, distance, time) `after` makes another
 * leg: the stop before it, a place at either end, or the way has changed. Their
 * measurements are of a journey no longer planned, and are to be cleared.
 */
export function staleLegs(before: readonly TripStop[], after: readonly TripStop[]): string[] {
  const was = legsOf(before);
  const now = legsOf(after);
  return after
    .filter((stop) => measured(stop) && was.has(stop.id) && was.get(stop.id) !== now.get(stop.id))
    .map((stop) => stop.id);
}

/** The lodging of the night that begins on `day`: checked in that day or before, out after. */
export function lodgingTonight(
  day: string,
  bookings: readonly TripBooking[],
): TripBooking | undefined {
  return bookings.find((booking) => {
    if (booking.bookingKind !== 'lodging') return false;
    const start = dayOf(booking.startAt);
    const end = dayOf(booking.endAt);
    return start !== undefined && start <= day && (end === undefined ? start === day : day < end);
  });
}

/**
 * The items of a day in order: checkouts first, then the stops and the timed
 * banners by their clocks (a banner without one before the stops), and the
 * lodging of the night last. Stops are numbered ① ② … in their order.
 */
export function dayItems(
  day: string,
  stops: readonly TripStop[],
  bookings: readonly TripBooking[],
): DayItem[] {
  const banners = bookings.flatMap((booking) => bannersOn(day, booking));
  const checkouts = banners.filter((item) => item.kind === 'checkout');
  const timed = banners.filter((item) => item.kind !== 'checkout');
  const ordered = dayStops(day, stops);
  const items: DayItem[] = [...checkouts];
  const waiting = [...timed].sort((a, b) => clockKey(a).localeCompare(clockKey(b)));
  ordered.forEach((stop, index) => {
    const clock = stop.arriveTime ?? undefined;
    for (
      let next = waiting[0];
      next && (clockKey(next) === '' || (clock !== undefined && clockKey(next) <= clock));
      next = waiting[0]
    ) {
      items.push(next);
      waiting.shift();
    }
    items.push({ kind: 'stop', stop, number: index + 1 });
  });
  items.push(...waiting);
  const tonight = lodgingTonight(day, bookings);
  if (tonight) items.push({ kind: 'lodging', booking: tonight });
  return items;
}

/** A banner's clock for ordering: one without a clock goes first. */
function clockKey(item: DayItem): string {
  return item.kind === 'stop' || item.kind === 'lodging' ? '' : (item.at ?? '');
}

/** ①…⑳ for 1…20, the number itself past them. */
export function circled(number: number): string {
  return number >= 1 && number <= 20 ? String.fromCodePoint(0x2460 + number - 1) : String(number);
}

/** `5/1` of `2027-05-01`. */
export function shortDate(day: string): string {
  return `${String(Number(day.slice(5, 7)))}/${String(Number(day.slice(8, 10)))}`;
}

/** Nights and days of the trip: its dates where set, else its days with stops. */
export function nightsAndDays(
  settings: Pick<TripSettings, 'startDate' | 'endDate'>,
  days: readonly TripDaySummary[],
): { nights: number; days: number } {
  const { startDate, endDate } = settings;
  if (startDate && endDate && startDate <= endDate) {
    const count = Math.round((Date.parse(endDate) - Date.parse(startDate)) / 86_400_000) + 1;
    return { nights: count - 1, days: count };
  }
  if (days.length === 0) return { nights: 0, days: 0 };
  const first = days[0]?.dayDate ?? '';
  const last = days.at(-1)?.dayDate ?? first;
  const count = Math.round((Date.parse(last) - Date.parse(first)) / 86_400_000) + 1;
  return { nights: Math.max(0, count - 1), days: count };
}

/** The whole distance driven, walked, flown: the days' sums. */
export function totalKm(days: readonly TripDaySummary[]): number {
  return Math.round(days.reduce((sum, day) => sum + day.totalDistanceKm, 0));
}

/** How ready the trip is, 0–100: the tasks done and the things packed, of all of them. */
export function readiness(tasks: readonly TripTask[], packing: readonly TripPackingItem[]): number {
  const all = tasks.length + packing.length;
  if (all === 0) return 0;
  const done =
    tasks.filter((task) => task.done).length + packing.filter((item) => item.packed).length;
  return Math.round((done / all) * 100);
}

/** An amount in minor units, written in its currency for `locale`. */
export function formatMoney(minor: number, currency: string, locale: string): string {
  const exponent = currencyExponent(currency);
  const amount = minor / 10 ** exponent;
  try {
    return new Intl.NumberFormat(locale, {
      style: 'currency',
      currency: currency.toUpperCase(),
      maximumFractionDigits: exponent,
      minimumFractionDigits: exponent,
    }).format(amount);
  } catch {
    return `${amount.toFixed(exponent)} ${currency}`;
  }
}

/** Minor units from what a person typed (`12.5`, `12,000`), for `currency`; undefined for nonsense. */
export function parseMoney(text: string, currency: string): number | undefined {
  const cleaned = text.replace(/[\s,]/g, '');
  const exponent = currencyExponent(currency);
  if (!new RegExp(`^\\d+(\\.\\d{0,${String(exponent)}})?$`).test(cleaned)) return undefined;
  return Math.round(Number(cleaned) * 10 ** exponent);
}

/** The longest run of days a trip's dates fill in on their own; longer, only days with stops. */
const MAX_FILLED_DAYS = 62;

/**
 * The days a booking is on the plan: those it puts a banner on (a flight's
 * departure, a rental car's pick-up and return, a pass's start, a lodging's
 * checkout) and the day a lodging is checked in, where it has a night to show
 * (`lodgingTonight`: not one checked in and out on a date, or out before it
 * was in). A booking with no date, or of a kind this app does not know, is on
 * none, and every day it is on has something of it to show (`dayItems`).
 */
export function bookingDays(booking: TripBooking): string[] {
  const days = [dayOf(booking.startAt), dayOf(booking.endAt)].flatMap((day) => {
    if (day === undefined) return [];
    const shown =
      lodgingTonight(day, [booking]) !== undefined || bannersOn(day, booking).length > 0;
    return shown ? [day] : [];
  });
  return [...new Set(days)];
}

/**
 * The days of the plan, in order: every day from the trip's start to its end
 * where both are set (not more than two months), every day with a stop, and
 * every day a booking is on (`bookingDays`), so that a flight, a rental car
 * or a lodging shows on its day before any stop is put there.
 */
export function tripDayDates(
  settings: Pick<TripSettings, 'startDate' | 'endDate'>,
  stops: readonly Pick<TripStop, 'dayDate'>[],
  bookings: readonly TripBooking[] = [],
): string[] {
  const dates = new Set([...stops.map((stop) => stop.dayDate), ...bookings.flatMap(bookingDays)]);
  const { startDate, endDate } = settings;
  if (
    startDate &&
    endDate &&
    (daysBetween(startDate, endDate) ?? -1) >= 0 &&
    (daysBetween(startDate, endDate) ?? 0) < MAX_FILLED_DAYS
  ) {
    for (let day = startDate; day <= endDate; day = addDays(day, 1)) dates.add(day);
  } else if (startDate) {
    dates.add(startDate);
  }
  return [...dates].sort();
}
