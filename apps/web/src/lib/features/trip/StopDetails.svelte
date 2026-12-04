<!--
  A stop as one who reads the trip without changing it sees it (a companion
  by the public link, a member who may only read): its times, its place and
  the ways there, what was noted about it, and its vouchers. Only what the
  reader was given is here: a public link's copy leaves the notes out when the
  trip keeps them to itself.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { TripStop } from '$lib/state/trip-types.ts';

  import MapLinks from './MapLinks.svelte';
  import type { TripFiles } from './trip-files.ts';
  import TripDrawer from './TripDrawer.svelte';
  import Vouchers from './Vouchers.svelte';

  interface Props {
    open: boolean;
    stop: TripStop;
    files: TripFiles;
    returnFocus: () => HTMLElement | null | undefined;
  }

  let { open = $bindable(), stop, files, returnFocus }: Props = $props();

  const times = $derived([stop.arriveTime, stop.departTime].filter(Boolean).join('–'));
  const notes = $derived(
    [
      [m.trip_parking(), stop.parking],
      [m.trip_meal(), stop.mealNote],
      [m.trip_open_hours(), stop.openHours],
      [m.trip_reservation_time(), stop.reservationTime ?? ''],
      [
        m.trip_elevation(),
        typeof stop.elevationM === 'number' ? `${String(stop.elevationM)} m` : '',
      ],
      [m.trip_note(), stop.tipsNote],
    ].filter(([, value]) => value !== ''),
  );
  /** A link of the web only: what was typed as one is not followed as anything else. */
  const weather = $derived(/^https?:\/\//i.test(stop.weatherUrl) ? stop.weatherUrl : undefined);
</script>

<TripDrawer
  bind:open
  title={stop.title}
  description={times || undefined}
  {returnFocus}
  testId="trip-stop-details"
>
  <div class="details">
    {#if stop.hoursOrReservationWarning}
      <p class="warning">⚠ {stop.hoursOrReservationWarning}</p>
    {/if}
    {#if stop.placeName || stop.formattedAddress}
      <p class="place">
        {stop.placeName}
        {#if stop.formattedAddress}<span class="muted">{stop.formattedAddress}</span>{/if}
      </p>
    {/if}
    {#if typeof stop.lat === 'number' && typeof stop.lng === 'number'}
      <MapLinks
        place={{
          lat: stop.lat,
          lng: stop.lng,
          label: stop.placeName || stop.title,
          googlePlaceId: stop.googlePlaceId ?? undefined,
        }}
        countryCode={stop.countryCode}
      />
    {/if}
    {#if notes.length > 0}
      <dl class="notes" data-testid="trip-stop-notes">
        {#each notes as [label, value] (label)}
          <dt>{label}</dt>
          <dd>{value}</dd>
        {/each}
      </dl>
    {/if}
    {#if weather}
      <a class="link" href={weather} target="_blank" rel="noopener noreferrer">
        {m.trip_weather_link()}
      </a>
    {/if}
    {#if stop.fileIds.length > 0}
      <div class="vouchers">
        <span class="muted">{m.trip_voucher()}</span>
        <Vouchers fileIds={stop.fileIds} {files} />
      </div>
    {/if}
  </div>
</TripDrawer>

<style>
  .details {
    display: grid;
    gap: 0.875rem;
    font-size: var(--text-sm);
  }
  .warning {
    color: var(--destructive);
  }
  .place {
    display: grid;
    gap: 0.125rem;
  }
  .muted {
    color: var(--muted-foreground);
  }
  .notes {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: 0.375rem 0.75rem;
  }
  .notes dt {
    color: var(--muted-foreground);
  }
  .notes dd {
    overflow-wrap: anywhere;
    white-space: pre-line;
  }
  .link {
    display: inline-flex;
    align-items: center;
    min-height: 2.75rem;
    color: var(--primary);
  }
  .vouchers {
    display: grid;
    gap: 0.25rem;
  }
</style>
