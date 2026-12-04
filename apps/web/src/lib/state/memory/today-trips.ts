/**
 * The trips of the hub of today in memory, as the server reads them: those
 * under way or starting within a week (`D-7` to their last day) with today's
 * stops and the bookings that start today, and the bookings whose free
 * cancellation ends within three days.
 */
import { addDays, daysBetween } from '../../logic/trip-days.ts';
import type { TodayTripCancelWarning, TodayTripItem, TodayWorkspaceMeta } from '../backend.ts';

import type { MemoryContainerContext } from './container-ops.ts';

/** How many of a section the hub is given at most, as the server's `TODAY_SECTION_LIMIT`. */
const LIMIT = 100;

export function memoryTodayTrips(
  ctx: MemoryContainerContext,
  workspaceId: string,
  meta: TodayWorkspaceMeta,
  today: string,
): {
  trips: TodayTripItem[];
  hasMoreTrips: boolean;
  tripCancelWarnings: TodayTripCancelWarning[];
  hasMoreTripCancelWarnings: boolean;
} {
  const soon = addDays(today, 7);
  const cancelBy = addDays(today, 3);
  const trips: TodayTripItem[] = [];
  const warnings: TodayTripCancelWarning[] = [];
  for (const container of ctx.world.containers.values()) {
    if (container.workspaceId !== workspaceId || container.kind !== 'trip') continue;
    if (!(ctx.world.members.get(container.id) ?? []).some((one) => one.userId === ctx.userId))
      continue;
    const trip = ctx.world.trips.get(container.id);
    if (!trip) continue;
    const { startDate, endDate } = trip.settings;
    const todayStops = trip.stops
      .filter((stop) => stop.dayDate === today)
      .sort((a, b) => a.sortOrder - b.sortOrder)
      .map(({ id, title, placeName, arriveTime, departTime }) => ({
        stopId: id,
        title,
        placeName,
        arriveTime: arriveTime ?? null,
        departTime: departTime ?? null,
      }));
    const todayCheckins = trip.bookings
      .filter((booking) => booking.startAt.startsWith(today))
      .sort((a, b) => a.startAt.localeCompare(b.startAt))
      .map(({ id, bookingKind, provider, confirmationNo, startAt }) => ({
        bookingId: id,
        bookingKind,
        provider,
        confirmationNo,
        startAt,
      }));
    const shown =
      startDate && endDate
        ? startDate <= soon && endDate >= today
        : startDate
          ? startDate <= soon && startDate >= today
          : endDate
            ? endDate >= today
            : todayStops.length > 0 || todayCheckins.length > 0;
    if (shown) {
      trips.push({
        workspace: meta,
        containerId: container.id,
        tripTitle: container.title,
        tripIcon: container.icon ?? '',
        startDate: startDate ?? '',
        endDate: endDate ?? '',
        daysUntilStart: startDate ? (daysBetween(today, startDate) ?? 0) : 0,
        todayStops,
        todayCheckins,
      });
    }
    for (const booking of trip.bookings) {
      const until = booking.freeCancelUntil;
      if (!until || until < today || until > cancelBy) continue;
      warnings.push({
        workspace: meta,
        containerId: container.id,
        tripTitle: container.title,
        bookingId: booking.id,
        bookingKind: booking.bookingKind,
        provider: booking.provider,
        freeCancelUntil: until,
        daysLeft: daysBetween(today, until) ?? 0,
      });
    }
  }
  trips.sort(
    (a, b) => a.daysUntilStart - b.daysUntilStart || a.containerId.localeCompare(b.containerId),
  );
  warnings.sort(
    (a, b) =>
      a.freeCancelUntil.localeCompare(b.freeCancelUntil) || a.bookingId.localeCompare(b.bookingId),
  );
  return {
    trips: trips.slice(0, LIMIT),
    hasMoreTrips: trips.length > LIMIT,
    tripCancelWarnings: warnings.slice(0, LIMIT),
    hasMoreTripCancelWarnings: warnings.length > LIMIT,
  };
}
