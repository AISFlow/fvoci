<!--
  A booking where it falls in a day of the plan: a flight's banner (number,
  times, terminal, reference, voucher), a rental car's pick-up or return, a
  pass, the checkout of a lodging at the top of its day, and the lodging of
  the night at the bottom (check-in, address, free cancellation, directions,
  voucher).
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { bannerPlace, clockOf, type DayItem } from '$lib/logic/trip-timeline.ts';
  import type { TripBooking } from '$lib/state/trip-types.ts';

  import MapLinks from './MapLinks.svelte';
  import PnrCopy from './PnrCopy.svelte';
  import type { TripFiles } from './trip-files.ts';
  import { BOOKING_MARK, wallTime } from './trip-format.ts';
  import Vouchers from './Vouchers.svelte';

  interface Props {
    item: Exclude<DayItem, { kind: 'stop' }>;
    files: TripFiles;
  }

  let { item, files }: Props = $props();

  const booking = $derived(item.booking);
  /** A rental's pick-up at its origin, its return at its destination; a lodging at its address. */
  const where = $derived(bannerPlace(item.kind, booking));

  function heading(): string {
    switch (item.kind) {
      case 'flight':
        return m.trip_flight_banner({ code: booking.codeOrFlightNo || booking.provider });
      case 'pickup':
        return m.trip_rental_pickup({ provider: booking.provider });
      case 'return':
        return m.trip_rental_return({ provider: booking.provider });
      case 'pass':
        return booking.provider;
      case 'checkout':
        return m.trip_checkout({ provider: booking.provider });
      case 'lodging':
        return m.trip_lodging_tonight({ provider: booking.provider });
    }
  }

  const when = (b: TripBooking): string =>
    [clockOf(b.startAt), clockOf(b.endAt)].filter(Boolean).join('–');
</script>

<div class="banner" data-kind={item.kind} data-testid={`trip-banner-${item.kind}`}>
  <div class="banner-head">
    <span class="banner-mark" aria-hidden="true">{BOOKING_MARK[booking.bookingKind]}</span>
    <strong class="banner-title">{heading()}</strong>
    {#if item.kind === 'flight' || item.kind === 'pass'}
      <span class="banner-time">{when(booking)}</span>
    {:else if item.kind !== 'lodging' && item.at}
      <span class="banner-time">{item.at}</span>
    {/if}
  </div>
  {#if item.kind === 'flight'}
    <p class="banner-line">
      {booking.originOrRegion} → {booking.destinationOrAddress}
      {#if booking.terminalOrRoom}· {m.trip_terminal({ terminal: booking.terminalOrRoom })}{/if}
    </p>
  {:else if item.kind === 'lodging'}
    <p class="banner-line">
      {#if clockOf(booking.startAt)}{m.trip_check_in_at({ time: clockOf(booking.startAt) ?? '' })} ·{/if}
      {booking.destinationOrAddress}
    </p>
    {#if booking.freeCancelUntil}
      <span class="free-cancel" data-testid="trip-free-cancel">
        {m.trip_free_cancel_until({ when: wallTime(booking.freeCancelUntil) })}
      </span>
    {/if}
  {:else if item.kind === 'pickup' || item.kind === 'return'}
    <p class="banner-line" data-testid="trip-rental-place">{where.address}</p>
  {/if}
  <div class="banner-tools">
    {#if booking.confirmationNo}<PnrCopy code={booking.confirmationNo} />{/if}
    {#if item.kind === 'lodging' || item.kind === 'pickup' || item.kind === 'return'}
      <MapLinks place={where.place} countryCode={booking.countryCode} directions="drive" />
    {/if}
    {#if booking.fileIds.length > 0}<Vouchers fileIds={booking.fileIds} {files} />{/if}
  </div>
</div>

<style>
  .banner {
    display: grid;
    gap: 0.375rem;
    padding: 0.75rem 0.875rem;
    border: 1px solid var(--border);
    border-inline-start: 4px solid var(--option-blue);
    border-radius: var(--radius-lg);
    background: var(--card);
  }
  .banner[data-kind='lodging'],
  .banner[data-kind='checkout'] {
    border-inline-start-color: var(--option-purple);
  }
  .banner[data-kind='pickup'],
  .banner[data-kind='return'] {
    border-inline-start-color: var(--option-orange);
  }
  .banner-head {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: baseline;
  }
  .banner-title {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .banner-time {
    margin-inline-start: auto;
    font-variant-numeric: tabular-nums;
    color: var(--muted-foreground);
    font-size: var(--text-sm);
  }
  .banner-line {
    font-size: var(--text-sm);
    color: var(--muted-foreground);
    overflow-wrap: anywhere;
  }
  .banner-tools {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
    align-items: center;
  }
  .free-cancel {
    justify-self: start;
    padding: 0.125rem 0.5rem;
    border-radius: 999px;
    background: var(--muted);
    color: var(--foreground);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }
</style>
