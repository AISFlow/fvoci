<!--
  Adding a booking or changing one: its kind, who provides it, its numbers,
  when it starts and ends (a day, and a time if there is one: wall-clock
  times of the place, kept as written), from where to where, free
  cancellation, the cost, and where it is on a map.
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { currencyExponent } from '$lib/logic/trip-settle.ts';
  import { parseMoney } from '$lib/logic/trip-timeline.ts';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { NewTripBooking, TripBooking, TripBookingKind } from '$lib/state/trip-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';

  import PlaceInput from './PlaceInput.svelte';
  import TripDrawer from './TripDrawer.svelte';
  import { bookingKindName, changedFields, type FoundPlace } from './trip-format.ts';

  interface Props {
    open: boolean;
    booking: TripBooking | undefined;
    kind: TripBookingKind;
    edit: TripStore;
    currency: string;
    returnFocus: () => HTMLElement | null | undefined;
  }

  let { open = $bindable(), booking, kind, edit, currency, returnFocus }: Props = $props();

  const uid = $props.id();
  const start = untrack(() => booking);
  const split = (at: string | null | undefined): [string, string] => [
    at?.slice(0, 10) ?? '',
    at?.slice(11, 16) ?? '',
  ];
  const join = (day: string, clock: string): string =>
    day ? (clock ? `${day}T${clock}` : day) : '';
  let bookingKind = $state<TripBookingKind>(start?.bookingKind ?? untrack(() => kind));
  let provider = $state(start?.provider ?? '');
  let code = $state(start?.codeOrFlightNo ?? '');
  let confirmation = $state(start?.confirmationNo ?? '');
  let origin = $state(start?.originOrRegion ?? '');
  let destination = $state(start?.destinationOrAddress ?? '');
  const [day0, clock0] = split(start?.startAt);
  const [day1, clock1] = split(start?.endAt);
  const [day2, clock2] = split(start?.freeCancelUntil);
  let startDay = $state(day0);
  let startClock = $state(clock0);
  let endDay = $state(day1);
  let endClock = $state(clock1);
  let cancelDay = $state(day2);
  let cancelClock = $state(clock2);
  let terminal = $state(start?.terminalOrRoom ?? '');
  let baggage = $state(start?.baggageNote ?? '');
  let guests = $state(start?.guestsOrDrivers ?? '');
  let policy = $state(start?.policyNote ?? '');
  let costCurrency = $state(start?.currency || untrack(() => currency));
  let cost = $state(
    typeof start?.totalCostMinor === 'number'
      ? String(
          start.totalCostMinor / 10 ** currencyExponent(start.currency || untrack(() => currency)),
        )
      : '',
  );
  let place = $state<FoundPlace | undefined>();
  let saving = $state(false);
  let failed = $state(false);
  let costInvalid = $state(false);

  const KINDS: readonly TripBookingKind[] = ['flight', 'rental_car', 'lodging', 'transit_or_pass'];

  /** The booking as written, or undefined while its cost is not an amount of its currency. */
  function fields(): NewTripBooking | undefined {
    const upper = costCurrency.trim().toUpperCase();
    // Empty is no cost; anything else must read as an amount, never be dropped in silence.
    const minor = cost.trim() ? parseMoney(cost, upper) : null;
    if (minor === undefined) return undefined;
    return {
      bookingKind,
      provider: provider.trim(),
      codeOrFlightNo: code.trim(),
      confirmationNo: confirmation.trim(),
      originOrRegion: origin.trim(),
      destinationOrAddress: destination.trim(),
      startAt: join(startDay, startClock),
      endAt: join(endDay, endClock),
      freeCancelUntil: join(cancelDay, cancelClock) || null,
      terminalOrRoom: terminal.trim(),
      baggageNote: baggage.trim(),
      guestsOrDrivers: guests.trim(),
      policyNote: policy.trim(),
      currency: upper,
      totalCostMinor: minor,
      // A new place replaces the old one whole: what it does not have is cleared.
      ...(place
        ? {
            lat: place.lat,
            lng: place.lng,
            googlePlaceId: place.googlePlaceId ?? null,
            countryCode: place.countryCode ?? null,
          }
        : {}),
    };
  }

  async function run(work: () => Promise<unknown>): Promise<void> {
    saving = true;
    failed = false;
    try {
      await work();
      open = false;
    } catch {
      failed = true;
    } finally {
      saving = false;
    }
  }

  function save(event: SubmitEvent): void {
    event.preventDefault();
    if (!provider.trim() || saving) return;
    const draft = fields();
    costInvalid = draft === undefined;
    if (!draft) return;
    void run(() =>
      booking
        ? edit.patch('bookings', booking.id, changedFields(draft, start))
        : edit.add('bookings', draft),
    );
  }
</script>

<TripDrawer
  bind:open
  title={booking ? m.trip_edit_booking() : m.trip_add_booking()}
  {returnFocus}
  testId="trip-booking-drawer"
>
  <form id={`${uid}-form`} class="form" onsubmit={save}>
    <label class="field">
      <span>{m.trip_booking_kind()}</span>
      <select class="select" bind:value={bookingKind} data-testid="trip-booking-kind">
        {#each KINDS as one (one)}<option value={one}>{bookingKindName(one)}</option>{/each}
      </select>
    </label>
    <label class="field">
      <span>{m.trip_provider()}</span>
      <Input bind:value={provider} required data-testid="trip-booking-provider" />
    </label>
    <div class="pair">
      <label class="field">
        <span>{m.trip_code_or_flight()}</span><Input
          bind:value={code}
          data-testid="trip-booking-code"
        />
      </label>
      <label class="field">
        <span>{m.trip_confirmation()}</span><Input
          bind:value={confirmation}
          data-testid="trip-booking-pnr"
        />
      </label>
    </div>
    <div class="pair">
      <label class="field">
        <span>{m.trip_origin()}</span><Input
          bind:value={origin}
          data-testid="trip-booking-origin"
        />
      </label>
      <label class="field">
        <span>{m.trip_destination()}</span><Input
          bind:value={destination}
          data-testid="trip-booking-destination"
        />
      </label>
    </div>
    <div class="pair">
      <label class="field">
        <span>{m.trip_starts()}</span><Input
          type="date"
          bind:value={startDay}
          data-testid="trip-booking-start-day"
        />
      </label>
      <label class="field">
        <span>{m.trip_time()}</span><Input
          type="time"
          bind:value={startClock}
          data-testid="trip-booking-start-time"
        />
      </label>
    </div>
    <div class="pair">
      <label class="field">
        <span>{m.trip_ends()}</span><Input
          type="date"
          bind:value={endDay}
          data-testid="trip-booking-end-day"
        />
      </label>
      <label class="field">
        <span>{m.trip_time()}</span><Input
          type="time"
          bind:value={endClock}
          data-testid="trip-booking-end-time"
        />
      </label>
    </div>
    <div class="pair">
      <label class="field">
        <span>{m.trip_terminal_or_room()}</span><Input bind:value={terminal} />
      </label>
      <label class="field">
        <span>{m.trip_guests_or_drivers()}</span><Input bind:value={guests} />
      </label>
    </div>
    <label class="field">
      <span>{m.trip_baggage()}</span><Input
        bind:value={baggage}
        data-testid="trip-booking-baggage"
      />
    </label>
    <div class="pair">
      <label class="field">
        <span>{m.trip_free_cancel()}</span><Input
          type="date"
          bind:value={cancelDay}
          data-testid="trip-booking-cancel-day"
        />
      </label>
      <label class="field">
        <span>{m.trip_time()}</span><Input type="time" bind:value={cancelClock} />
      </label>
    </div>
    <div class="pair pair-amount">
      <label class="field">
        <span>{m.trip_cost()}</span><Input
          inputmode="decimal"
          bind:value={cost}
          aria-invalid={costInvalid || undefined}
          aria-describedby={costInvalid ? `${uid}-cost-invalid` : undefined}
          data-testid="trip-booking-cost"
        />
      </label>
      <label class="field">
        <span>{m.trip_currency()}</span><Input
          bind:value={costCurrency}
          maxlength={3}
          data-testid="trip-booking-currency"
        />
      </label>
    </div>
    {#if costInvalid}
      <p
        id={`${uid}-cost-invalid`}
        role="alert"
        class="failed"
        data-testid="trip-booking-cost-invalid"
      >
        {m.trip_amount_invalid()}
      </p>
    {/if}
    <label class="field"><span>{m.trip_policy()}</span><Input bind:value={policy} /></label>
    <div class="field">
      <label for={`${uid}-place`}>{m.trip_place()}</label>
      <PlaceInput
        id={`${uid}-place`}
        at={place ?? { lat: start?.lat, lng: start?.lng }}
        onPlace={(found: FoundPlace) => (place = found)}
      />
    </div>
    {#if failed}<p role="alert" class="failed">{m.trip_save_failed()}</p>{/if}
  </form>
  {#snippet footer()}
    {#if booking}
      <Button
        variant="destructive"
        class="drawer-foot-start roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-booking-delete"
        onclick={() => void run(() => edit.remove('bookings', booking.id))}
      >
        {m.trip_delete()}
      </Button>
    {:else}
      <Button
        variant="outline"
        class="roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-booking-cancel"
        onclick={() => (open = false)}
      >
        {m.shared_cancel()}
      </Button>
    {/if}
    <Button
      type="submit"
      form={`${uid}-form`}
      class="min-w-20 roomy:min-h-touch"
      disabled={saving}
      data-testid="trip-booking-save"
    >
      {m.trip_save()}
    </Button>
  {/snippet}
</TripDrawer>

<style>
  .form {
    display: grid;
    gap: 0.875rem;
    min-width: 0;
  }
  .field {
    display: grid;
    gap: 0.25rem;
    min-width: 0;
    font-size: var(--text-sm);
  }
  .field > span,
  .field > label {
    color: var(--muted-foreground);
  }
  /* Two fields of a row share it, however wide the value of either (iOS's dates and times). */
  .pair {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 0.75rem;
    min-width: 0;
  }
  /* A sum has the room; its currency is three letters. */
  .pair-amount {
    grid-template-columns: minmax(0, 2fr) minmax(5.5rem, 1fr);
  }
  .failed {
    color: var(--destructive);
    font-size: var(--text-sm);
  }
</style>
