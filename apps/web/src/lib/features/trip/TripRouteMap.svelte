<!--
  The route of the days shown, drawn here as vectors (no map tiles, no map
  script): the stops as numbered pins ① ② ③, the lodgings as 🏨, Plan B as ★
  where asked, each leg as its route where one was measured
  (`routePolyline`) or a curve, with its time and distance. A pin and its card
  are one: pressing a pin selects the stop (and its card scrolls into view),
  selecting a card brings its pin to the middle. Wheel, buttons and dragging
  zoom and pan; `Fit Day` shows them all again. Where the trip may ask the map
  service of its organization (`picture`), a picture of the map can be shown
  instead; without one, or offline, the vectors are the map.
-->
<script lang="ts">
  import { onDestroy, untrack } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Room } from '$lib/layout/room.svelte.ts';
  import {
    fitView,
    midpointOf,
    panBy,
    pathOf,
    toScreen,
    zoomAt,
    type MapView,
  } from '$lib/logic/trip-map.ts';
  import { decodePolyline, geodesicPoints } from '$lib/logic/trip-polyline.ts';
  import { circled } from '$lib/logic/trip-timeline.ts';
  import type { GeoPoint, TripStop } from '$lib/state/trip-types.ts';

  import { duration, km, type MapMark } from './trip-format.ts';

  interface Props {
    /** The stops shown, each day in order; those without a place are left out. */
    stops: readonly TripStop[];
    numbers: ReadonlyMap<string, number>;
    lodgings: readonly MapMark[];
    planB: readonly MapMark[];
    selected: string | undefined;
    onSelect: (stopId: string) => void;
    /** Changes when the days shown change: the map fits them again. */
    fitKey: string;
    /** A picture of the map from the organization's map service; none where the trip keeps to itself. */
    picture?: ((width: number, height: number) => Promise<Blob>) | undefined;
  }

  interface Shot {
    key: string;
    url: string;
  }

  let { stops, numbers, lodgings, planB, selected, onSelect, fitKey, picture }: Props = $props();

  const box = new Room();
  const placed = $derived(
    stops.filter(
      (stop): stop is TripStop & GeoPoint =>
        typeof stop.lat === 'number' && typeof stop.lng === 'number',
    ),
  );
  const everything = $derived<GeoPoint[]>([...placed, ...lodgings, ...planB]);
  const fitted = $derived(fitView(everything, box.width || 320, box.height || 320));
  const reset = (_shown: string): MapView | undefined => undefined;
  /** The days shown and how many points: a string, so a new reading of the same is no change. */
  const shownKey = $derived(`${fitKey}:${String(everything.length)}`);
  /** Where the reader moved the map to; forgotten when other days (or points) are shown. */
  let moved = $derived<MapView | undefined>(reset(shownKey));
  const view = $derived(moved ?? fitted);
  /**
   * Whether the trip may show the service's picture. `picture` is made anew with
   * every reading of the trip, so its being there, not its identity, is what
   * counts: withdrawn, the picture is put away and the vectors are the map.
   */
  const allowed = $derived(picture !== undefined);
  const off = (_allowed: boolean): boolean => false;
  const none = (_allowed: boolean): Shot | undefined => undefined;
  let showPicture = $derived(off(allowed));
  /** The last picture come, and the days (`fitKey`) it is of. */
  let shot = $derived(none(allowed));
  /** A picture is of the days it was asked for: other days shown, it is not theirs. */
  const pictureUrl = $derived(shot?.key === fitKey ? shot.url : undefined);
  let pictureFailed = $state(false);
  /** Pictures asked; an answer to an older ask than the last is dropped. */
  let pictureTurn = 0;
  let asking: string | undefined;
  /**
   * The object URL of the picture held, made and revoked here and not by an effect: one that
   * follows the state would not have run yet if the map is folded away, or the picture
   * withdrawn, in the turn the URL was made in, and nothing would then revoke it.
   */
  let held: string | undefined;
  function release(): void {
    if (held !== undefined) URL.revokeObjectURL(held);
    held = undefined;
  }
  // An answer that comes once the map is gone is of an ask older than any: dropped, so that no
  // object URL is made after the release below, which nothing would revoke.
  onDestroy(() => {
    pictureTurn += 1;
    release();
  });

  const at = (point: GeoPoint): { x: number; y: number } =>
    toScreen(point, view, box.width, box.height);

  /** The legs between consecutive stops of a day: the measured route, else a curve. */
  const legs = $derived(
    placed.flatMap((stop, index) => {
      const before = placed[index - 1];
      if (before?.dayDate !== stop.dayDate) return [];
      const decoded = stop.routePolyline ? decodePolyline(stop.routePolyline) : [];
      const line = decoded.length >= 2 ? decoded : geodesicPoints(before, stop, 16);
      return [{ id: stop.id, line, stop }];
    }),
  );

  // Brings the pin of a stop selected (from its card) to the middle when it is off the map.
  $effect(() => {
    const stop = placed.find((one) => one.id === selected);
    if (!stop) return;
    untrack(() => {
      if (box.width === 0) return;
      const point = toScreen(stop, view, box.width, box.height);
      if (point.x < 24 || point.y < 24 || point.x > box.width - 24 || point.y > box.height - 24) {
        moved = panBy(view, box.width / 2 - point.x, box.height / 2 - point.y);
      }
    });
  });

  let dragging: { x: number; y: number; id: number } | undefined;
  function onpointerdown(event: PointerEvent): void {
    if ((event.target as Element).closest('[data-pin]')) return;
    dragging = { x: event.clientX, y: event.clientY, id: event.pointerId };
    (event.currentTarget as Element).setPointerCapture(event.pointerId);
  }
  function onpointermove(event: PointerEvent): void {
    if (dragging?.id !== event.pointerId) return;
    moved = panBy(view, event.clientX - dragging.x, event.clientY - dragging.y);
    dragging = { ...dragging, x: event.clientX, y: event.clientY };
  }
  function onpointerup(): void {
    dragging = undefined;
  }
  function onwheel(event: WheelEvent): void {
    event.preventDefault();
    const rect = (event.currentTarget as Element).getBoundingClientRect();
    moved = zoomAt(
      view,
      event.deltaY < 0 ? 1.25 : 0.8,
      event.clientX - rect.left,
      event.clientY - rect.top,
      box.width,
      box.height,
    );
  }
  const zoom = (factor: number): void => {
    moved = zoomAt(view, factor, box.width / 2, box.height / 2, box.width, box.height);
  };

  async function askPicture(ask: (width: number, height: number) => Promise<Blob>, key: string) {
    pictureTurn += 1;
    const mine = pictureTurn;
    asking = key;
    pictureFailed = false;
    try {
      const blob = await ask(Math.round(box.width), Math.round(box.height));
      // Kept only for the days still shown: a slow answer for others does not replace theirs.
      if (mine === pictureTurn && allowed && key === fitKey) {
        release();
        held = URL.createObjectURL(blob);
        shot = { key, url: held };
      }
    } catch {
      if (mine !== pictureTurn) return;
      pictureFailed = true;
      showPicture = false;
    } finally {
      if (mine === pictureTurn) asking = undefined;
    }
  }
  // Shown, the picture of the days shown is asked for: again when other days are shown.
  $effect(() => {
    const ask = picture;
    const key = fitKey;
    if (!showPicture || !ask || pictureUrl || asking === key) return;
    void untrack(() => askPicture(ask, key));
  });
  // The picture withdrawn (and with it the one come): the URL held is of no use.
  $effect(() => {
    if (shot === undefined) release();
  });
</script>

<div class="map" data-testid="trip-map" {@attach box.attach}>
  {#if showPicture && pictureUrl}
    <img
      class="map-picture"
      src={pictureUrl}
      alt={m.trip_map_picture()}
      data-testid="trip-map-picture"
    />
  {:else}
    <svg
      class="map-svg"
      width={box.width}
      height={box.height}
      role="group"
      aria-label={m.trip_route_map()}
      {onpointerdown}
      {onpointermove}
      {onpointerup}
      onpointercancel={onpointerup}
      {onwheel}
    >
      {#if box.width > 0}
        {#each legs as leg (leg.id)}
          {@const points = leg.line.map(at)}
          {@const middle = midpointOf(points)}
          <path class="map-leg" d={pathOf(points)} data-mode={leg.stop.transitMode} />
          {#if typeof leg.stop.transitMinutes === 'number' || typeof leg.stop.distanceKm === 'number'}
            <g
              class="map-badge"
              transform={`translate(${middle.x.toFixed(1)} ${middle.y.toFixed(1)})`}
              data-testid="trip-map-leg"
            >
              <rect x="-38" y="-10" width="76" height="20" rx="10" />
              <text text-anchor="middle" dy="4">
                {[
                  typeof leg.stop.transitMinutes === 'number'
                    ? duration(leg.stop.transitMinutes)
                    : '',
                  typeof leg.stop.distanceKm === 'number' ? km(leg.stop.distanceKm) : '',
                ]
                  .filter(Boolean)
                  .join(' · ')}
              </text>
            </g>
          {/if}
        {/each}
        {#each planB as mark (mark.id)}
          {@const p = at(mark)}
          <text
            class="map-star"
            x={p.x}
            y={p.y}
            text-anchor="middle"
            dy="6"
            data-testid="trip-map-planb"
          >
            ★<title>{mark.title}</title>
          </text>
        {/each}
        {#each lodgings as mark (mark.id)}
          {@const p = at(mark)}
          <text
            class="map-lodging"
            x={p.x}
            y={p.y}
            text-anchor="middle"
            dy="7"
            data-testid="trip-map-lodging"
          >
            🏨<title>{mark.title}</title>
          </text>
        {/each}
        {#each placed as stop (stop.id)}
          {@const p = at(stop)}
          <g
            class="map-pin"
            data-pin={stop.id}
            data-selected={selected === stop.id ? '' : undefined}
            data-testid="trip-map-pin"
            transform={`translate(${p.x.toFixed(1)} ${p.y.toFixed(1)})`}
            role="button"
            tabindex="0"
            aria-label={`${circled(numbers.get(stop.id) ?? 0)} ${stop.title}`}
            aria-pressed={selected === stop.id}
            onclick={() => {
              onSelect(stop.id);
            }}
            onkeydown={(event: KeyboardEvent) => {
              if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault();
                onSelect(stop.id);
              }
            }}
          >
            <!-- A finger's reach round the dot (44 px), drawn in nothing. -->
            <circle class="pin-hit" r="22" />
            <circle class="pin-dot" r={selected === stop.id ? 15 : 12} />
            <text text-anchor="middle" dy="4">{numbers.get(stop.id) ?? ''}</text>
          </g>
        {/each}
      {/if}
    </svg>
    {#if everything.length === 0}
      <p class="map-empty">{m.trip_map_empty()}</p>
    {/if}
  {/if}
  <div class="map-tools">
    <button
      type="button"
      class="map-tool"
      aria-label={m.trip_zoom_in()}
      onclick={() => {
        zoom(1.5);
      }}
    >
      +
    </button>
    <button
      type="button"
      class="map-tool"
      aria-label={m.trip_zoom_out()}
      onclick={() => {
        zoom(1 / 1.5);
      }}
    >
      −
    </button>
    <button
      type="button"
      class="map-tool map-fit"
      data-testid="trip-map-fit"
      onclick={() => (moved = undefined)}
    >
      {m.trip_fit_day()}
    </button>
    {#if picture}
      <button
        type="button"
        class="map-tool map-fit"
        aria-pressed={showPicture}
        data-testid="trip-map-picture-toggle"
        onclick={() => (showPicture = !showPicture)}
      >
        {m.trip_map_picture_toggle()}
      </button>
    {/if}
  </div>
  {#if pictureFailed}<p class="map-note" role="status">{m.trip_map_picture_failed()}</p>{/if}
</div>

<style>
  .map {
    position: relative;
    width: 100%;
    height: 100%;
    min-height: 16rem;
    overflow: hidden;
    border-radius: var(--radius-lg);
    background: color-mix(in oklab, var(--option-blue) 8%, var(--background));
    touch-action: none;
  }
  .map-svg {
    display: block;
    cursor: grab;
    user-select: none;
  }
  .map-picture {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .map-leg {
    fill: none;
    stroke: var(--primary);
    stroke-width: 3;
    stroke-linecap: round;
    opacity: 0.75;
  }
  .map-leg[data-mode='walk'] {
    stroke-dasharray: 4 6;
  }
  .map-leg[data-mode='flight'],
  .map-leg[data-mode='ferry'] {
    stroke-dasharray: 10 6;
  }
  .map-badge rect {
    fill: var(--background);
    stroke: var(--border);
  }
  .map-badge text {
    fill: var(--foreground);
    font-size: 10px;
    font-variant-numeric: tabular-nums;
  }
  .map-pin {
    cursor: pointer;
    outline: none;
  }
  .pin-hit {
    fill: transparent;
  }
  .pin-dot {
    fill: var(--primary);
    stroke: var(--background);
    stroke-width: 2;
  }
  .map-pin[data-selected] .pin-dot {
    fill: var(--destructive);
  }
  .map-pin:focus-visible .pin-dot {
    stroke: var(--ring);
    stroke-width: 4;
  }
  .map-pin text {
    fill: var(--primary-foreground);
    font-size: 12px;
    font-weight: 700;
    pointer-events: none;
  }
  .map-star {
    fill: var(--option-yellow);
    font-size: 20px;
  }
  .map-lodging {
    font-size: 18px;
  }
  .map-empty,
  .map-note {
    position: absolute;
    inset-inline: 0;
    top: 40%;
    padding: 0 1rem;
    text-align: center;
    font-size: var(--text-sm);
    color: var(--muted-foreground);
  }
  .map-note {
    top: auto;
    bottom: 3.5rem;
  }
  .map-tools {
    position: absolute;
    right: 0.5rem;
    bottom: 0.5rem;
    display: flex;
    gap: 0.25rem;
  }
  .map-tool {
    min-width: 2.75rem;
    min-height: 2.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--background);
    font-size: var(--text-base);
  }
  .map-fit {
    padding: 0 0.625rem;
    font-size: var(--text-xs);
  }
  .map-tool[aria-pressed='true'] {
    background: var(--accent);
  }
  .map-tool:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
</style>
