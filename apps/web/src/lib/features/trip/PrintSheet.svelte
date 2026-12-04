<!--
  One A4 page to keep in the car: the trip's dates, each day on a line with
  its lodging, the bookings with their references, and whom to call. Hidden
  on the screen; when the page is printed from a trip, it is all that is
  printed.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import {
    circled,
    dayItems,
    dayNumbering,
    lodgingTonight,
    nightsAndDays,
    shortDate,
    tripDayDates,
  } from '$lib/logic/trip-timeline.ts';

  import { bookingKindName, wallTime, type TripShown } from './trip-format.ts';

  let { trip }: { trip: TripShown } = $props();

  const days = $derived(tripDayDates(trip.settings, trip.stops, trip.bookings));
  const numberOf = $derived(dayNumbering(trip.settings, trip.stops, trip.bookings));
  const span = $derived(nightsAndDays(trip.settings, trip.days));
  const lineOf = (day: string): string =>
    dayItems(day, trip.stops, trip.bookings)
      .flatMap((item) =>
        item.kind === 'stop'
          ? [`${circled(item.number)} ${item.stop.arriveTime ?? ''} ${item.stop.title}`]
          : [],
      )
      .join('  ');
</script>

<div class="print-sheet" data-trip-print aria-hidden="true">
  <h1>{trip.container.title || m.trip_untitled()}</h1>
  <p class="print-meta">
    {#if trip.settings.startDate}{trip.settings.startDate} ~ {trip.settings.endDate ?? ''} ·{/if}
    {m.trip_nights_days({ nights: span.nights, days: span.days })}
  </p>
  <h2>{m.trip_print_contacts()}</h2>
  <table>
    <tbody>
      {#each trip.contacts as contact (contact.id)}
        <tr>
          <th>{contact.name}</th>
          <td>{contact.roleOrLabel}</td>
          <td class="print-phone">{contact.phone || m.trip_needs_input()}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  <h2>{m.trip_tab_plan()}</h2>
  <table>
    <tbody>
      {#each days as day (day)}
        {@const lodging = lodgingTonight(day, trip.bookings)}
        <tr>
          <th class="print-day">Day {numberOf(day)} · {shortDate(day)}</th>
          <td>{lineOf(day)}</td>
          <td>{lodging ? `🏨 ${lodging.provider}` : ''}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  <h2>{m.trip_tab_bookings()}</h2>
  <table>
    <tbody>
      {#each trip.bookings as booking (booking.id)}
        <tr>
          <th>{bookingKindName(booking.bookingKind)}</th>
          <td>{booking.provider} {booking.codeOrFlightNo} · {wallTime(booking.startAt)}</td>
          <td class="print-phone">{booking.confirmationNo}</td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  .print-sheet {
    display: none;
  }
  @media print {
    :global(body:has([data-trip-print]) *) {
      visibility: hidden;
    }
    .print-sheet,
    .print-sheet * {
      visibility: visible;
    }
    .print-sheet {
      position: absolute;
      inset: 0 auto auto 0;
      display: block;
      width: 100%;
      max-height: 270mm;
      overflow: hidden;
      /* Long text without a space (a name, a reference) wraps inside the page. */
      overflow-wrap: anywhere;
      font-size: 9.5pt;
      line-height: 1.35;
      color: var(--foreground);
    }
    h1 {
      font-size: 15pt;
      font-weight: 700;
    }
    h2 {
      margin-top: 4mm;
      font-size: 11pt;
      font-weight: 700;
      border-bottom: 0.5pt solid var(--border);
    }
    table {
      width: 100%;
      border-collapse: collapse;
    }
    th,
    td {
      padding: 0.6mm 1.5mm;
      text-align: start;
      vertical-align: top;
      border-bottom: 0.3pt solid var(--border);
    }
    th {
      font-weight: 600;
    }
    .print-day {
      white-space: nowrap;
    }
    .print-phone {
      font-variant-numeric: tabular-nums;
      font-weight: 600;
    }
    .print-meta {
      color: var(--muted-foreground);
    }
  }
</style>
