<!--
  The trips of the hub of today, calm: one card for each trip under way or
  starting within a week, with today's stops and the bookings that start
  today (a flight, a lodging's check-in, a car to pick up), and below them
  the bookings whose free cancellation ends within three days. A card opens
  the trip; a deadline opens the trip at its bookings.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { TodayTripCancelWarning, TodayTripItem } from '$lib/state/backend.ts';

  interface Props {
    trips: readonly TodayTripItem[];
    warnings: readonly TodayTripCancelWarning[];
    /** The space a trip is in, as the hub names it. */
    spaceOf: (item: TodayTripItem | TodayTripCancelWarning) => string;
    onOpen: (item: TodayTripItem) => void;
    onOpenBookings: (warning: TodayTripCancelWarning) => void;
  }

  let { trips, warnings, spaceOf, onOpen, onOpenBookings }: Props = $props();

  const MARK: Record<string, string> = {
    flight: '✈️',
    lodging: '🏨',
    rental_car: '🚗',
    transit_or_pass: '🎫',
  };

  function when(trip: TodayTripItem): string {
    return trip.daysUntilStart > 0
      ? m.today_trip_starts_in({ days: trip.daysUntilStart })
      : m.today_trip_under_way({ day: 1 - trip.daysUntilStart });
  }

  const clock = (at: string): string => at.slice(11, 16);
</script>

{#if trips.length > 0 || warnings.length > 0}
  <section class="grid min-w-0 grid-cols-1 gap-2" data-testid="today-hub-trips">
    <h3 class="text-sm font-semibold text-muted-foreground">{m.today_trip_title()}</h3>
    <ul class="grid grid-cols-1 gap-1.5">
      {#each trips as trip (trip.containerId)}
        <li class="min-w-0">
          <button
            type="button"
            class="flex w-full min-w-0 flex-col items-start gap-0.5 rounded-md border px-3 py-2 text-left hover:bg-accent/50 roomy:min-h-touch"
            data-testid="today-trip"
            onclick={() => {
              onOpen(trip);
            }}
          >
            <span class="block w-full min-w-0 truncate font-medium">
              {trip.tripIcon || '✈️'}
              {trip.tripTitle || m.today_trip_untitled()}
            </span>
            <span class="block w-full min-w-0 truncate text-xs text-muted-foreground">
              {when(trip)} · {spaceOf(trip)}
            </span>
            {#each trip.todayCheckins as checkin (checkin.bookingId)}
              <span class="block w-full min-w-0 truncate text-sm tabular-nums">
                {MARK[checkin.bookingKind] ?? '•'}
                {clock(checkin.startAt)}
                {checkin.provider}{checkin.confirmationNo ? ` · ${checkin.confirmationNo}` : ''}
              </span>
            {/each}
            {#each trip.todayStops as stop (stop.stopId)}
              <span class="block w-full min-w-0 truncate text-sm tabular-nums">
                📍 {stop.arriveTime ?? ''}{stop.departTime ? `–${stop.departTime}` : ''}
                {stop.title || stop.placeName}
              </span>
            {/each}
          </button>
        </li>
      {/each}
      {#each warnings as warning (warning.bookingId)}
        <li class="min-w-0">
          <button
            type="button"
            class="flex w-full min-w-0 flex-col items-start gap-0.5 rounded-md border px-3 py-2 text-left hover:bg-accent/50 roomy:min-h-touch"
            data-testid="today-trip-cancel"
            onclick={() => {
              onOpenBookings(warning);
            }}
          >
            <span class="block w-full min-w-0 truncate font-medium">
              {MARK[warning.bookingKind] ?? '•'}
              {m.today_trip_free_cancel({ days: warning.daysLeft, date: warning.freeCancelUntil })}
            </span>
            <span class="block w-full min-w-0 truncate text-xs text-muted-foreground">
              {warning.provider} · {warning.tripTitle || m.today_trip_untitled()} · {spaceOf(
                warning,
              )}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/if}
