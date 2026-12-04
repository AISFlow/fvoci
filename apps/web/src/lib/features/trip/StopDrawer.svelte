<!--
  Adding a stop to a day, or changing one: its title, its day (another day
  moves it there, last), when one arrives and leaves, where it is (a pasted
  link or coordinates, or a name looked up), how one gets there from the stop
  before, and what else is worth knowing (parking, a meal, a note, opening
  hours, a reservation, the altitude, the weather). A stop already there also
  has its vouchers, and can go to Plan B or be deleted.
-->
<script lang="ts">
  import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
  import { untrack } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { NewTripStop, TripStop, TripTransitMode } from '$lib/state/trip-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import PlaceInput from './PlaceInput.svelte';
  import TripDrawer from './TripDrawer.svelte';
  import type { TripFiles } from './trip-files.ts';
  import {
    changedFields,
    modeName,
    TRANSIT_MODES,
    type FoundPlace,
    type TripShown,
  } from './trip-format.ts';
  import Vouchers from './Vouchers.svelte';

  interface Props {
    open: boolean;
    /** The stop to change; none to add one to `day`. */
    stop: TripStop | undefined;
    day: string;
    trip: TripShown;
    edit: TripStore;
    files: TripFiles;
    returnFocus: () => HTMLElement | null | undefined;
  }

  let { open = $bindable(), stop, day, trip, edit, files, returnFocus }: Props = $props();

  const uid = $props.id();
  const start = untrack(() => stop);
  let title = $state(start?.title ?? '');
  let dayDate = $state(start?.dayDate ?? untrack(() => day));
  let arriveTime = $state(start?.arriveTime ?? '');
  let departTime = $state(start?.departTime ?? '');
  let transitMode = $state<TripTransitMode>(start?.transitMode ?? 'drive');
  let place = $state<FoundPlace | undefined>();
  let parking = $state(start?.parking ?? '');
  let mealNote = $state(start?.mealNote ?? '');
  let tipsNote = $state(start?.tipsNote ?? '');
  let openHours = $state(start?.openHours ?? '');
  let reservationTime = $state(start?.reservationTime ?? '');
  /** A number input's value: a number, or nothing when it is empty or not a number. */
  let elevation = $state<number | null | undefined>(start?.elevationM ?? null);
  let weatherUrl = $state(start?.weatherUrl ?? '');
  let saving = $state(false);
  let failed = $state(false);

  const current = $derived(stop ? trip.stops.find((one) => one.id === stop.id) : undefined);
  const geoAllowed = $derived(trip.geoStatus?.externalGeoAllowed === true);

  async function search(query: string) {
    const api = await edit.api();
    return api.searchPlaces(edit.workspaceId, edit.tripId, query);
  }

  /** The fields of the form, as the server takes them. */
  function fields(): NewTripStop {
    return {
      title: title.trim(),
      dayDate,
      arriveTime: arriveTime || null,
      departTime: departTime || null,
      transitMode,
      parking,
      mealNote,
      tipsNote,
      openHours,
      reservationTime: reservationTime || null,
      elevationM:
        typeof elevation === 'number' && Number.isFinite(elevation) ? Math.round(elevation) : null,
      weatherUrl: weatherUrl.trim(),
      // A new place replaces all of the old one: what it does not say is cleared, so that
      // the old place's ID, address, country, or zone cannot stay with the new spot.
      ...(place
        ? {
            lat: place.lat,
            lng: place.lng,
            placeName: place.label ?? '',
            googlePlaceId: place.googlePlaceId ?? null,
            formattedAddress: place.formattedAddress ?? '',
            countryCode: place.countryCode ?? null,
            ianaTz: place.ianaTz ?? null,
            mapsUrl: place.mapsUrl ?? '',
            ...(place.openHours && !openHours ? { openHours: place.openHours } : {}),
          }
        : {}),
    };
  }

  /** The order after the last stop of `date`, for a stop moved there. */
  function lastOf(date: string): number {
    return (
      Math.max(0, ...trip.stops.filter((one) => one.dayDate === date).map((one) => one.sortOrder)) +
      10
    );
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!title.trim() || !dayDate || saving) return;
    saving = true;
    failed = false;
    try {
      const draft = fields();
      if (stop) {
        const moved = dayDate !== stop.dayDate;
        await edit.patch('stops', stop.id, {
          ...changedFields(draft, start),
          ...(moved ? { sortOrder: lastOf(dayDate) } : {}),
        });
      } else {
        await edit.add('stops', draft);
      }
      open = false;
    } catch {
      failed = true;
    } finally {
      saving = false;
    }
  }

  async function act(run: () => Promise<unknown>): Promise<void> {
    saving = true;
    failed = false;
    try {
      await run();
      open = false;
    } catch {
      failed = true;
    } finally {
      saving = false;
    }
  }
</script>

<TripDrawer
  bind:open
  title={stop ? m.trip_edit_stop() : m.trip_add_stop()}
  {returnFocus}
  testId="trip-stop-drawer"
>
  <form id={`${uid}-form`} class="form" onsubmit={(event) => void save(event)}>
    <label class="field">
      <span>{m.trip_stop_title()}</span>
      <Input bind:value={title} required data-testid="trip-stop-title" />
    </label>
    <label class="field">
      <span>{stop ? m.trip_move_to_day() : m.trip_stop_day()}</span>
      <Input type="date" bind:value={dayDate} required data-testid="trip-stop-day" />
    </label>
    <div class="pair">
      <label class="field">
        <span>{m.trip_arrive()}</span>
        <Input type="time" bind:value={arriveTime} data-testid="trip-stop-arrive" />
      </label>
      <label class="field">
        <span>{m.trip_depart()}</span>
        <Input type="time" bind:value={departTime} data-testid="trip-stop-depart" />
      </label>
    </div>
    <div class="field">
      <label for={`${uid}-place`}>{m.trip_place()}</label>
      <PlaceInput
        id={`${uid}-place`}
        at={place ?? { lat: current?.lat, lng: current?.lng }}
        search={geoAllowed ? search : undefined}
        onPlace={(found: FoundPlace) => {
          place = found;
          if (!title.trim() && found.label) title = found.label;
        }}
      />
    </div>
    <label class="field">
      <span>{m.trip_transit_mode()}</span>
      <select class="select" bind:value={transitMode} data-testid="trip-stop-mode">
        {#each TRANSIT_MODES as mode (mode)}
          <option value={mode}>{modeName(mode)}</option>
        {/each}
      </select>
    </label>
    <details class="more">
      <summary>
        <ChevronRightIcon class="more-chevron size-4 shrink-0" aria-hidden="true" />
        {m.trip_more_fields()}
      </summary>
      <div class="more-fields">
        <label class="field"><span>{m.trip_parking()}</span><Input bind:value={parking} /></label>
        <label class="field"><span>{m.trip_meal()}</span><Input bind:value={mealNote} /></label>
        <label class="field">
          <span>{m.trip_open_hours()}</span><Input
            bind:value={openHours}
            placeholder="09:00-18:00"
          />
        </label>
        <label class="field">
          <span>{m.trip_reservation_time()}</span>
          <Input type="time" bind:value={reservationTime} />
        </label>
        <label class="field">
          <span>{m.trip_elevation()}</span>
          <Input
            type="number"
            inputmode="numeric"
            bind:value={elevation}
            data-testid="trip-stop-elevation"
          />
        </label>
        <label class="field">
          <span>{m.trip_weather_link()}</span><Input
            inputmode="url"
            bind:value={weatherUrl}
            data-testid="trip-stop-weather"
          />
        </label>
        <label class="field">
          <span>{m.trip_note()}</span><Textarea bind:value={tipsNote} rows={3} />
        </label>
      </div>
    </details>
    {#if current}
      <div class="field">
        <span>{m.trip_voucher()}</span>
        <Vouchers
          fileIds={current.fileIds}
          {files}
          onChange={(fileIds: string[]) => edit.patch('stops', current.id, { fileIds })}
        />
      </div>
    {/if}
    {#if failed}<p role="alert" class="failed">{m.trip_save_failed()}</p>{/if}
  </form>
  {#snippet footer()}
    {#if stop}
      <Button
        variant="destructive"
        class="drawer-foot-start roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-stop-delete"
        onclick={() => void act(() => edit.remove('stops', stop.id))}
      >
        {m.trip_delete()}
      </Button>
      <Button
        variant="outline"
        class="roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-stop-demote"
        onclick={() => void act(() => edit.demote(stop.id, {}))}
      >
        {m.trip_to_plan_b()}
      </Button>
    {:else}
      <Button
        variant="outline"
        class="roomy:min-h-touch"
        disabled={saving}
        data-testid="trip-stop-cancel"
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
      data-testid="trip-stop-save"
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
  /* Two fields of a row share it, however wide the value of either (iOS's times). */
  .pair {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 0.75rem;
    min-width: 0;
  }
  /* The more fields are a section that opens: a marker that turns, a line above. */
  .more {
    min-width: 0;
    padding-top: 0.25rem;
    border-top: 1px solid var(--border);
  }
  .more > summary {
    display: flex;
    gap: 0.375rem;
    align-items: center;
    min-height: 2.75rem;
    margin-inline: -0.5rem;
    padding-inline: 0.5rem;
    border-radius: var(--radius-md);
    cursor: pointer;
    list-style: none;
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--foreground);
  }
  .more > summary::-webkit-details-marker {
    display: none;
  }
  @media (hover: hover) {
    .more > summary:hover {
      background: var(--muted);
    }
  }
  .more > summary :global(.more-chevron) {
    color: var(--muted-foreground);
    transition: transform 150ms;
  }
  .more[open] > summary :global(.more-chevron) {
    transform: rotate(90deg);
  }
  .more-fields {
    display: grid;
    gap: 0.75rem;
    min-width: 0;
    padding-top: 0.25rem;
  }
  .failed {
    color: var(--destructive);
    font-size: var(--text-sm);
  }
</style>
