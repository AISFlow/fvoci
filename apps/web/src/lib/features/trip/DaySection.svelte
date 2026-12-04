<!--
  One day of the plan. Its head: `Day 1 · 5/1`, the time spent moving alone
  (`🚗 2시간 15분 · 150 km`) apart from the time spent at the stops, a change
  of time zone, a reminder to fill up before a long drive, and the whole
  day's route in Google Maps. Then its items in order (`dayItems`): bookings
  as banners, stops as cards with the legs between them, tonight's lodging.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { googleRouteUrl } from '$lib/logic/trip-links.ts';
  import { shortDate, type DayItem } from '$lib/logic/trip-timeline.ts';
  import type { TripDaySummary, TripStop } from '$lib/state/trip-types.ts';

  import BookingBanner from './BookingBanner.svelte';
  import StopCard from './StopCard.svelte';
  import type { TripFiles } from './trip-files.ts';
  import { duration, km } from './trip-format.ts';

  interface Props {
    day: string;
    number: number;
    summary: TripDaySummary | undefined;
    items: readonly DayItem[];
    selected: string | undefined;
    canEdit: boolean;
    files: TripFiles;
    measuring: ReadonlySet<string>;
    onSelect: (stop: TripStop) => void;
    onOpen: (stop: TripStop, opener: HTMLElement) => void;
    onMove: (stop: TripStop, step: -1 | 1) => void;
    onShift: (stop: TripStop, minutes: number) => void;
    onMeasure: (stop: TripStop, previous: TripStop) => void;
    onMap: (stop: TripStop) => void;
    onAdd: (day: string, opener: HTMLElement) => void;
  }

  let {
    day,
    number,
    summary,
    items,
    selected,
    canEdit,
    files,
    measuring,
    onSelect,
    onOpen,
    onMove,
    onShift,
    onMeasure,
    onMap,
    onAdd,
  }: Props = $props();

  const stops = $derived(items.flatMap((item) => (item.kind === 'stop' ? [item.stop] : [])));
  const dayRoute = $derived(
    summary?.multiStopMapsUrl ??
      (stops.length >= 2
        ? googleRouteUrl(
            stops.map((stop) => ({
              lat: stop.lat,
              lng: stop.lng,
              label: stop.placeName || stop.title,
            })),
            stops[1]?.transitMode,
          )
        : undefined),
  );
</script>

<section class="day" aria-labelledby={`day-${day}`} data-testid="trip-day" data-day={day}>
  <header class="day-head">
    <h2 id={`day-${day}`} class="day-title">
      {m.trip_day_label({ number, date: shortDate(day) })}
    </h2>
    {#if summary && (summary.totalTransitMinutes > 0 || summary.totalDistanceKm > 0)}
      <span class="day-fact" data-testid="trip-day-transit">
        🚗 {duration(summary.totalTransitMinutes)} · {km(summary.totalDistanceKm)}
      </span>
    {/if}
    {#if summary && summary.totalStayMinutes > 0}
      <span class="day-fact" data-testid="trip-day-stay">
        {m.trip_stay({ time: duration(summary.totalStayMinutes) })}
      </span>
    {/if}
    {#if summary?.timezoneShiftLabel}
      <span class="day-badge" data-testid="trip-day-tz">🕒 {summary.timezoneShiftLabel}</span>
    {/if}
    {#if summary?.fuelRecommended}
      <span class="day-badge" data-testid="trip-day-fuel">⛽ {m.trip_fuel_recommended()}</span>
    {/if}
    {#if dayRoute}
      <a
        class="day-route"
        href={dayRoute}
        target="_blank"
        rel="noopener noreferrer"
        data-testid="trip-day-route"
      >
        {m.trip_day_route()}
      </a>
    {/if}
  </header>
  <ol class="day-items">
    {#each items as item (item.kind === 'stop' ? item.stop.id : `${item.kind}-${item.booking.id}`)}
      <li>
        {#if item.kind === 'stop'}
          {@const at = stops.indexOf(item.stop)}
          {@const previous = stops[at - 1]}
          <StopCard
            stop={item.stop}
            number={item.number}
            {previous}
            selected={selected === item.stop.id}
            {canEdit}
            first={at === 0}
            last={at === stops.length - 1}
            measuring={measuring.has(item.stop.id)}
            {onSelect}
            {onOpen}
            {onMove}
            {onShift}
            onMeasure={(stop: TripStop) => {
              if (previous) onMeasure(stop, previous);
            }}
            {onMap}
          />
        {:else}
          <BookingBanner {item} {files} />
        {/if}
      </li>
    {/each}
  </ol>
  {#if canEdit}
    <button
      type="button"
      class="day-add"
      data-testid="trip-add-stop"
      onclick={(event) => {
        onAdd(day, event.currentTarget);
      }}
    >
      + {m.trip_add_stop()}
    </button>
  {/if}
</section>

<style>
  .day {
    display: grid;
    gap: 0.5rem;
    padding: 1rem;
  }
  .day-head {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem 0.75rem;
    align-items: center;
    font-variant-numeric: tabular-nums;
  }
  .day-title {
    font-size: var(--text-base);
    font-weight: 600;
  }
  .day-fact {
    font-size: var(--text-sm);
    color: var(--muted-foreground);
  }
  .day-badge {
    padding: 0.125rem 0.5rem;
    border-radius: 999px;
    background: var(--muted);
    font-size: var(--text-xs);
  }
  .day-route {
    display: inline-flex;
    align-items: center;
    margin-inline-start: auto;
    font-size: var(--text-sm);
    color: var(--primary);
  }
  /* Roomy as the `roomy:` variant is: the density chosen, or a finger where none is. */
  :global([data-density='comfortable']) .day-route {
    min-height: 2.75rem;
  }
  @media (pointer: coarse) {
    :global(html:not([data-density])) .day-route {
      min-height: 2.75rem;
    }
  }
  .day-items {
    display: grid;
    gap: 0.25rem;
  }
  .day-add {
    justify-self: start;
    min-height: 2.75rem;
    padding: 0 0.875rem;
    border: 1px dashed var(--border);
    border-radius: var(--radius-lg);
    color: var(--muted-foreground);
    font-size: var(--text-sm);
  }
  .day-add:hover {
    background: var(--accent);
  }
  .day-add:focus-visible,
  .day-route:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
</style>
