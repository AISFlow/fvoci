<!--
  Bookings and vouchers: every booking as a ticket, filtered by kind (all,
  flights, rental cars, lodgings, tickets and passes), in the order they
  begin. One who may change the trip adds and changes them here, and attaches
  their vouchers.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { TripBooking, TripBookingKind } from '$lib/state/trip-types.ts';

  import BookingCard from './BookingCard.svelte';
  import BookingDrawer from './BookingDrawer.svelte';
  import type { TripFiles } from './trip-files.ts';
  import { BOOKING_MARK, bookingKindName, type TripShown } from './trip-format.ts';

  interface Props {
    trip: TripShown;
    edit?: TripStore | undefined;
    files: TripFiles;
    locale: string;
  }

  let { trip, edit, files, locale }: Props = $props();

  const KINDS: readonly TripBookingKind[] = ['flight', 'rental_car', 'lodging', 'transit_or_pass'];
  let filter = $state<TripBookingKind | 'all'>('all');
  let drawer = $state<{ open: boolean; booking: TripBooking | undefined; key: number }>({
    open: false,
    booking: undefined,
    key: 0,
  });
  let opener: HTMLElement | null = null;

  const canEdit = $derived(edit?.canEdit ?? false);
  const shown = $derived(
    trip.bookings
      .filter((booking) => filter === 'all' || booking.bookingKind === filter)
      .sort(
        (a, b) =>
          (a.startAt || '9999').localeCompare(b.startAt || '9999') || a.sortOrder - b.sortOrder,
      ),
  );

  function open(booking: TripBooking | undefined, from: HTMLElement): void {
    opener = from;
    drawer = { open: true, booking, key: drawer.key + 1 };
  }
</script>

<div class="bookings" data-testid="trip-bookings">
  <div class="filters" role="toolbar" aria-label={m.trip_booking_filter()}>
    <button
      type="button"
      class="chip"
      aria-pressed={filter === 'all'}
      data-testid="trip-filter-all"
      onclick={() => (filter = 'all')}
    >
      {m.trip_filter_all()}
    </button>
    {#each KINDS as kind (kind)}
      <button
        type="button"
        class="chip"
        aria-pressed={filter === kind}
        data-testid={`trip-filter-${kind}`}
        onclick={() => (filter = kind)}
      >
        <span aria-hidden="true">{BOOKING_MARK[kind]}</span>
        {bookingKindName(kind)}
      </button>
    {/each}
    {#if canEdit}
      <button
        type="button"
        class="chip chip-add"
        data-testid="trip-add-booking"
        onclick={(event) => {
          open(undefined, event.currentTarget);
        }}
      >
        + {m.trip_add_booking()}
      </button>
    {/if}
  </div>
  <ul class="list">
    {#each shown as booking (booking.id)}
      <li>
        <BookingCard
          {booking}
          {files}
          {locale}
          onFiles={canEdit && edit
            ? (fileIds: string[]) => edit.patch('bookings', booking.id, { fileIds })
            : undefined}
          onEdit={canEdit
            ? (from: HTMLElement) => {
                open(booking, from);
              }
            : undefined}
        />
      </li>
    {:else}
      <li class="empty">{m.trip_bookings_empty()}</li>
    {/each}
  </ul>
</div>

{#if edit && drawer.open}
  {#key drawer.key}
    <BookingDrawer
      bind:open={drawer.open}
      booking={drawer.booking}
      kind={filter === 'all' ? 'flight' : filter}
      {edit}
      currency={trip.settings.defaultTripCurrency}
      returnFocus={() => opener}
    />
  {/key}
{/if}

<style>
  .bookings {
    display: grid;
    gap: 1rem;
    max-width: 48rem;
    padding: 1rem;
  }
  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
  }
  .chip {
    display: inline-flex;
    gap: 0.25rem;
    align-items: center;
    min-height: 2.75rem;
    padding: 0 0.875rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: var(--text-sm);
  }
  .chip[aria-pressed='true'] {
    background: var(--primary);
    border-color: var(--primary);
    color: var(--primary-foreground);
  }
  .chip:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .chip-add {
    border-style: dashed;
    color: var(--muted-foreground);
  }
  .list {
    display: grid;
    gap: 0.75rem;
  }
  .empty {
    padding: 2rem 0;
    color: var(--muted-foreground);
  }
</style>
