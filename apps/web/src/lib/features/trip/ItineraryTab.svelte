<!--
  The plan of the days. Beside a wide pane, two columns: the days on the left
  (their pills at the top, then each day's bookings, stops and legs) and the
  route map on the right, which can be folded away. In a narrow pane the map
  is a sheet over the plan (`지도 보기`), closed with the back button. A pin and
  a card select each other. `하루 한 줄 요약` folds each day to one line; Plan B
  keeps places in reserve.
-->
<script lang="ts" module>
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  /** The map comes in its own chunk, the first time the plan is shown. */
  const mapChunk = new LazyChunk(() => import('./TripRouteMap.svelte'));
</script>

<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';

  import { focusRevealed } from '$lib/focus.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import { coverPane } from '$lib/layout/over-pane.svelte.ts';
  import { pane } from '$lib/layout/room.svelte.ts';
  import {
    dayItems,
    dayNumbering,
    legUnchanged,
    lodgingTonight,
    swapped,
    tripDayDates,
    type AskedLeg,
  } from '$lib/logic/trip-timeline.ts';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { TripStop } from '$lib/state/trip-types.ts';
  import { Switch } from '$lib/ui/switch/index.js';

  import DayPills from './DayPills.svelte';
  import DaySection from './DaySection.svelte';
  import MapLinks from './MapLinks.svelte';
  import OneLineDays from './OneLineDays.svelte';
  import PlanBDrawer from './PlanBDrawer.svelte';
  import StopDetails from './StopDetails.svelte';
  import StopDrawer from './StopDrawer.svelte';
  import type { TripFiles } from './trip-files.ts';
  import { mapMarks, type TripShown } from './trip-format.ts';

  interface Props {
    trip: TripShown;
    edit?: TripStore | undefined;
    files: TripFiles;
  }

  let { trip, edit, files }: Props = $props();

  const uid = $props.id();
  let shownDay = $state<string>();
  let selected = $state<string>();
  let oneLine = $state(false);
  let mapOpen = $state(false);
  let mapFolded = $state(false);
  let showPlanB = $state(false);
  let planBOpen = $state(false);
  let stopDrawer = $state<{ open: boolean; stop: TripStop | undefined; day: string; key: number }>({
    open: false,
    stop: undefined,
    day: '',
    key: 0,
  });
  /** The stop read by one who may not change it, in a drawer of its own. */
  let reading = $state({ open: false, stopId: '', key: 0 });
  const readStop = $derived(trip.stops.find((stop) => stop.id === reading.stopId));
  let opener: HTMLElement | null = null;
  const measuring = new SvelteSet<string>();

  const canEdit = $derived(edit?.canEdit ?? false);
  const days = $derived(tripDayDates(trip.settings, trip.stops, trip.bookings));
  const numberOf = $derived(dayNumbering(trip.settings, trip.stops, trip.bookings));
  const shownDays = $derived(shownDay && days.includes(shownDay) ? [shownDay] : days);
  const items = $derived(
    new Map(shownDays.map((day) => [day, dayItems(day, trip.stops, trip.bookings)])),
  );
  const mapStops = $derived(
    shownDays.flatMap((day) =>
      (items.get(day) ?? []).flatMap((item) => (item.kind === 'stop' ? [item.stop] : [])),
    ),
  );
  const numbers = $derived(
    new Map(
      shownDays.flatMap((day) =>
        (items.get(day) ?? []).flatMap((item) =>
          item.kind === 'stop' ? [[item.stop.id, item.number] as const] : [],
        ),
      ),
    ),
  );
  const lodgings = $derived(
    mapMarks(
      [...new Set(shownDays.flatMap((day) => lodgingTonight(day, trip.bookings) ?? []))],
      (booking) => booking.provider,
    ),
  );
  const planB = $derived(showPlanB ? mapMarks(trip.wishlist, (item) => item.title) : []);
  const selectedStop = $derived(trip.stops.find((stop) => stop.id === selected));
  const narrow = $derived(pane.measured && !pane.columns);
  const mapOut = $derived(narrow && mapOpen);
  const picture = $derived(
    edit && trip.geoStatus?.externalGeoAllowed
      ? async (width: number, height: number) => {
          const store = edit;
          const api = await store.api();
          return api.staticMap(store.workspaceId, store.tripId, { day: shownDay, width, height });
        }
      : undefined,
  );

  coverPane(() => mapOut);
  closeOnBack(
    () => mapOut,
    () => {
      mapOpen = false;
    },
  );

  function select(stopId: string): void {
    selected = stopId;
    if (mapOut) return;
    void tick().then(() => {
      document
        .querySelector(`[data-stop="${CSS.escape(stopId)}"]`)
        ?.scrollIntoView({ block: 'nearest' });
    });
  }

  function openStop(stop: TripStop | undefined, day: string, from: HTMLElement): void {
    opener = from;
    if (canEdit) stopDrawer = { open: true, stop, day, key: stopDrawer.key + 1 };
    else if (stop) reading = { open: true, stopId: stop.id, key: reading.key + 1 };
  }

  async function move(stop: TripStop, step: -1 | 1): Promise<void> {
    const store = edit;
    const swap = swapped(trip.stops, stop, step);
    if (!store || !swap) return;
    const patches = swap.map(([id, sortOrder]) => store.patch('stops', id, { sortOrder }));
    await Promise.all(patches).catch(() => undefined);
  }

  /** Whether the plan is still shown: a route that comes after it is closed is dropped. */
  let shown = true;
  onDestroy(() => {
    shown = false;
  });

  async function measure(stop: TripStop, previous: TripStop): Promise<void> {
    const store = edit;
    if (!store || typeof stop.lat !== 'number' || typeof stop.lng !== 'number') return;
    if (typeof previous.lat !== 'number' || typeof previous.lng !== 'number') return;
    const to = { lat: stop.lat, lng: stop.lng };
    const from = { lat: previous.lat, lng: previous.lng };
    const leg: AskedLeg = {
      stopId: stop.id,
      previousId: previous.id,
      from,
      to,
      mode: stop.transitMode,
    };
    measuring.add(stop.id);
    try {
      const api = await store.api();
      const route = await api.computeRoute(store.workspaceId, store.tripId, from, to, leg.mode);
      // A stop moved, the way changed or the order did while it was asked: the route is of no leg now.
      if (!shown || !legUnchanged(store.snapshot?.stops ?? [], leg)) return;
      await store.patch('stops', stop.id, {
        distanceKm: route.distanceKm,
        transitMinutes: route.transitMinutes,
        routePolyline: route.routePolyline ?? null,
      });
    } catch (error) {
      // A route not found is told as a refused patch is (`problem`).
      store.problem = error;
    } finally {
      measuring.delete(stop.id);
    }
  }

  async function openMap(from: HTMLElement | null): Promise<void> {
    opener = from;
    mapOpen = true;
    await tick();
    focusRevealed(document.getElementById(`${uid}-map-close`));
  }

  async function closeMap(): Promise<void> {
    mapOpen = false;
    await tick();
    focusRevealed(opener);
  }

  function onSheetKey(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      void closeMap();
    }
  }
</script>

<div class={['plan', !narrow && !mapFolded && 'plan-columns']} data-testid="trip-plan">
  <div class="plan-list" inert={mapOut}>
    <DayPills {days} {numberOf} shown={shownDay} onShow={(day?: string) => (shownDay = day)} />
    <div class="plan-bar">
      <label class="plan-switch">
        <Switch bind:checked={oneLine} data-testid="trip-one-line" />
        {m.trip_one_line()}
      </label>
      <button
        type="button"
        class="plan-tool"
        data-testid="trip-planb-open"
        onclick={(event) => {
          opener = event.currentTarget;
          planBOpen = true;
        }}
      >
        ★ {m.trip_plan_b()} ({trip.wishlist.length})
      </button>
      <label class="plan-switch">
        <Switch bind:checked={showPlanB} data-testid="trip-planb-pins" />
        {m.trip_plan_b_on_map()}
      </label>
      {#if narrow}
        <button
          type="button"
          class="plan-tool plan-map-open"
          data-testid="trip-map-open"
          onclick={(event) => void openMap(event.currentTarget)}
        >
          {m.trip_show_map()}
        </button>
      {:else}
        <button
          type="button"
          class="plan-tool"
          aria-pressed={!mapFolded}
          data-testid="trip-map-fold"
          onclick={() => (mapFolded = !mapFolded)}
        >
          {mapFolded ? m.trip_show_map() : m.trip_fold_map()}
        </button>
      {/if}
    </div>
    {#if days.length === 0}
      <div class="plan-empty">
        <p>{m.trip_plan_empty()}</p>
        {#if canEdit}
          <button
            type="button"
            class="plan-tool"
            data-testid="trip-add-first-stop"
            onclick={(event) => {
              openStop(undefined, trip.settings.startDate ?? '', event.currentTarget);
            }}
          >
            + {m.trip_add_stop()}
          </button>
        {/if}
      </div>
    {:else if oneLine}
      <OneLineDays days={shownDays} {numberOf} {items} summaries={trip.days} />
    {:else}
      {#each shownDays as day (day)}
        <DaySection
          {day}
          number={numberOf(day)}
          summary={trip.days.find((one) => one.dayDate === day)}
          items={items.get(day) ?? []}
          {selected}
          {canEdit}
          {files}
          {measuring}
          onSelect={(stop: TripStop) => (selected = stop.id)}
          onOpen={(stop: TripStop, from: HTMLElement) => {
            openStop(stop, stop.dayDate, from);
          }}
          onMove={(stop: TripStop, step: -1 | 1) => void move(stop, step)}
          onShift={(stop: TripStop, minutes: number) =>
            void edit?.shiftDay(stop.dayDate, stop.id, minutes).catch(() => undefined)}
          onMeasure={(stop: TripStop, previous: TripStop) => void measure(stop, previous)}
          onMap={(stop: TripStop) => {
            selected = stop.id;
            if (narrow)
              void openMap(
                document.activeElement instanceof HTMLElement ? document.activeElement : null,
              );
          }}
          onAdd={(on: string, from: HTMLElement) => {
            openStop(undefined, on, from);
          }}
        />
      {/each}
    {/if}
  </div>
  {#if (!narrow && !mapFolded) || mapOut}
    <section
      class={mapOut ? 'map-sheet' : 'plan-map'}
      role={mapOut ? 'dialog' : 'region'}
      aria-modal={mapOut ? 'true' : undefined}
      aria-label={m.trip_route_map()}
      onkeydown={mapOut ? onSheetKey : undefined}
    >
      {#if mapOut}
        <div class="map-sheet-head">
          <strong>{m.trip_route_map()}</strong>
          <button
            type="button"
            id={`${uid}-map-close`}
            class="plan-tool"
            data-testid="trip-map-close"
            onclick={() => void closeMap()}
          >
            {m.ui_close()}
          </button>
        </div>
      {/if}
      <div class="map-frame">
        {#if mapChunk.value}
          {@const TripRouteMap = mapChunk.value}
          <TripRouteMap
            stops={mapStops}
            {numbers}
            {lodgings}
            {planB}
            {selected}
            onSelect={select}
            fitKey={shownDay ?? 'all'}
            {picture}
          />
        {:else}
          <p
            class="map-loading"
            {@attach () => {
              mapChunk.ensure();
            }}
          >
            {m.app_loading()}
          </p>
        {/if}
      </div>
      {#if selectedStop}
        <div class="map-touch" data-testid="trip-map-selected">
          <strong>{numbers.get(selectedStop.id) ?? ''}. {selectedStop.title}</strong>
          <MapLinks
            place={{
              lat: selectedStop.lat,
              lng: selectedStop.lng,
              label: selectedStop.placeName || selectedStop.title,
              googlePlaceId: selectedStop.googlePlaceId ?? undefined,
            }}
            countryCode={selectedStop.countryCode}
            directions={selectedStop.transitMode === 'none' ? undefined : selectedStop.transitMode}
          />
        </div>
      {/if}
    </section>
  {/if}
</div>

{#if edit && stopDrawer.open}
  {#key stopDrawer.key}
    <StopDrawer
      bind:open={stopDrawer.open}
      stop={stopDrawer.stop}
      day={stopDrawer.day}
      {trip}
      {edit}
      {files}
      returnFocus={() => opener}
    />
  {/key}
{/if}
{#if readStop && reading.open}
  {#key reading.key}
    <StopDetails bind:open={reading.open} stop={readStop} {files} returnFocus={() => opener} />
  {/key}
{/if}
<PlanBDrawer
  bind:open={planBOpen}
  {trip}
  edit={canEdit ? edit : undefined}
  {days}
  day={shownDay}
  returnFocus={() => opener}
/>

<style>
  .plan {
    position: relative;
    min-height: 100%;
  }
  .plan-columns {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(18rem, 42%);
  }
  .plan-list {
    min-width: 0;
    padding-bottom: 2rem;
  }
  .plan-bar {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
    padding: 0.5rem 1rem 0;
    font-size: var(--text-sm);
  }
  .plan-switch {
    display: inline-flex;
    gap: 0.5rem;
    align-items: center;
    min-height: 2.75rem;
  }
  .plan-tool {
    min-height: 2.75rem;
    padding: 0 0.875rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: var(--text-sm);
    background: var(--background);
  }
  .plan-tool:hover {
    background: var(--accent);
  }
  .plan-tool:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .plan-map-open {
    margin-inline-start: auto;
  }
  .plan-empty {
    display: grid;
    justify-items: start;
    gap: 0.75rem;
    padding: 2rem 1rem;
    color: var(--muted-foreground);
  }
  .plan-map {
    position: sticky;
    top: 0;
    align-self: start;
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
    gap: 0.5rem;
    height: calc(100dvh - 11rem);
    min-height: 20rem;
    padding: 0.75rem 0.75rem 0.75rem 0;
  }
  .map-sheet {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    gap: 0.5rem;
    padding: calc(0.5rem + var(--safe-top)) calc(0.75rem + var(--safe-right))
      calc(0.75rem + var(--safe-bottom)) calc(0.75rem + var(--safe-left));
    background: var(--background);
  }
  .map-sheet-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .map-frame {
    min-height: 0;
  }
  .map-loading {
    padding: 2rem;
    text-align: center;
    color: var(--muted-foreground);
  }
  .map-touch {
    display: grid;
    gap: 0.375rem;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    font-size: var(--text-sm);
  }
  @media print {
    .plan-columns {
      display: block;
    }
    .plan-map,
    .plan-bar {
      display: none;
    }
  }
</style>
