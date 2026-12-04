<!--
  A booking as a ticket: what it is, who provides it, its number, when, from
  where to where, the terminal or room, the reference to copy, the baggage
  allowance, free cancellation, the place on a map, and its vouchers.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { formatMoney } from '$lib/logic/trip-timeline.ts';
  import type { TripBooking } from '$lib/state/trip-types.ts';

  import MapLinks from './MapLinks.svelte';
  import PnrCopy from './PnrCopy.svelte';
  import type { TripFiles } from './trip-files.ts';
  import { BOOKING_MARK, bookingKindName, wallTime } from './trip-format.ts';
  import Vouchers from './Vouchers.svelte';

  interface Props {
    booking: TripBooking;
    files: TripFiles;
    locale: string;
    onFiles?: ((fileIds: string[]) => Promise<unknown>) | undefined;
    onEdit?: ((opener: HTMLElement) => void) | undefined;
  }

  let { booking, files, locale, onFiles, onEdit }: Props = $props();

  const when = $derived([booking.startAt, booking.endAt].filter(Boolean).map(wallTime).join(' → '));
  const route = $derived(
    [booking.originOrRegion, booking.destinationOrAddress].filter(Boolean).join(' → '),
  );
  const placed = $derived(
    (typeof booking.lat === 'number' && typeof booking.lng === 'number') ||
      booking.destinationOrAddress !== '',
  );
</script>

<article class="ticket" data-kind={booking.bookingKind} data-testid="trip-booking">
  <header class="ticket-head">
    <span class="ticket-mark" aria-hidden="true">{BOOKING_MARK[booking.bookingKind]}</span>
    <span class="ticket-kind">{bookingKindName(booking.bookingKind)}</span>
    <strong class="ticket-title">
      {booking.provider}{booking.codeOrFlightNo ? ` · ${booking.codeOrFlightNo}` : ''}
    </strong>
    {#if onEdit}
      <button
        type="button"
        class="ticket-edit"
        data-testid="trip-booking-edit"
        onclick={(event) => {
          onEdit(event.currentTarget);
        }}
      >
        {m.trip_edit()}
      </button>
    {/if}
  </header>
  {#if when}<p class="ticket-when">{when}</p>{/if}
  {#if route}<p class="ticket-line">{route}</p>{/if}
  <dl class="ticket-facts">
    {#if booking.terminalOrRoom}
      <div>
        <dt>{m.trip_terminal_or_room()}</dt>
        <dd>{booking.terminalOrRoom}</dd>
      </div>
    {/if}
    {#if booking.guestsOrDrivers}
      <div>
        <dt>{m.trip_guests_or_drivers()}</dt>
        <dd>{booking.guestsOrDrivers}</dd>
      </div>
    {/if}
    {#if booking.baggageNote}
      <div>
        <dt>{m.trip_baggage()}</dt>
        <dd data-testid="trip-baggage">{booking.baggageNote}</dd>
      </div>
    {/if}
    {#if typeof booking.totalCostMinor === 'number' && booking.currency}
      <div>
        <dt>{m.trip_cost()}</dt>
        <dd>{formatMoney(booking.totalCostMinor, booking.currency, locale)}</dd>
      </div>
    {/if}
    {#if booking.policyNote}
      <div>
        <dt>{m.trip_policy()}</dt>
        <dd>{booking.policyNote}</dd>
      </div>
    {/if}
  </dl>
  <div class="ticket-tools">
    {#if booking.freeCancelUntil}
      <span class="free-cancel" data-testid="trip-free-cancel">
        {m.trip_free_cancel_until({ when: wallTime(booking.freeCancelUntil) })}
      </span>
    {/if}
    {#if booking.confirmationNo}<PnrCopy code={booking.confirmationNo} />{/if}
    {#if placed}
      <MapLinks
        place={{
          lat: booking.lat,
          lng: booking.lng,
          label: booking.destinationOrAddress || booking.provider,
          googlePlaceId: booking.googlePlaceId ?? undefined,
        }}
        countryCode={booking.countryCode}
      />
    {/if}
    <Vouchers fileIds={booking.fileIds} {files} onChange={onFiles} />
  </div>
</article>

<style>
  .ticket {
    display: grid;
    gap: 0.5rem;
    padding: 1rem;
    border: 1px solid var(--border);
    border-radius: calc(var(--radius) * 1.4);
    background: var(--card);
  }
  .ticket-head {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: baseline;
  }
  .ticket-kind {
    font-size: var(--text-xs);
    color: var(--muted-foreground);
  }
  .ticket-title {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .ticket-edit {
    min-height: 2.75rem;
    padding: 0 0.75rem;
    border-radius: var(--radius-md);
    font-size: var(--text-sm);
    color: var(--primary);
  }
  .ticket-edit:focus-visible {
    outline: 2px solid var(--ring);
  }
  .ticket-when {
    font-variant-numeric: tabular-nums;
    font-weight: 500;
  }
  .ticket-line {
    font-size: var(--text-sm);
    color: var(--muted-foreground);
    overflow-wrap: anywhere;
  }
  .ticket-facts {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(9rem, 1fr));
    gap: 0.375rem 1rem;
    font-size: var(--text-sm);
  }
  .ticket-facts dt {
    font-size: var(--text-xs);
    color: var(--muted-foreground);
  }
  .ticket-facts dd {
    overflow-wrap: anywhere;
  }
  .ticket-tools {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
    align-items: center;
  }
  .free-cancel {
    padding: 0.125rem 0.5rem;
    border-radius: 999px;
    background: var(--muted);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }
</style>
