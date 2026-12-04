<!--
  A stop of a day and, above it, the leg that brings one there from the stop
  before: `│ 🚗 35분 · 42 km [경로 길찾기] [실측 계산]`, and where the leg takes
  longer than the time between them, `이동 시간 20분 부족` with the later stops
  pushed on by 15 or 30 minutes. The card: `10:05–11:20`, the time spent, the
  title, a warning of opening hours or a reservation, a press on the map, and
  for one who may change the trip ↑ ↓ to move it within its day.
-->
<script lang="ts">
  import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
  import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { googleRouteUrl } from '$lib/logic/trip-links.ts';
  import { circled } from '$lib/logic/trip-timeline.ts';
  import type { TripStop } from '$lib/state/trip-types.ts';

  import { duration, km, MODE_MARK, modeName } from './trip-format.ts';

  interface Props {
    stop: TripStop;
    number: number;
    /** The stop before it on its day, where the leg starts. */
    previous: TripStop | undefined;
    selected: boolean;
    canEdit: boolean;
    first: boolean;
    last: boolean;
    measuring: boolean;
    onSelect: (stop: TripStop) => void;
    onOpen: (stop: TripStop, opener: HTMLElement) => void;
    onMove: (stop: TripStop, step: -1 | 1) => void;
    onShift: (stop: TripStop, minutes: number) => void;
    onMeasure: (stop: TripStop) => void;
    onMap: (stop: TripStop) => void;
  }

  let {
    stop,
    number,
    previous,
    selected,
    canEdit,
    first,
    last,
    measuring,
    onSelect,
    onOpen,
    onMove,
    onShift,
    onMeasure,
    onMap,
  }: Props = $props();

  const placed = (one: TripStop | undefined): boolean =>
    typeof one?.lat === 'number' && typeof one.lng === 'number';
  const routeUrl = $derived(
    previous && stop.transitMode !== 'none'
      ? googleRouteUrl(
          [previous, stop].map((one) => ({
            lat: one.lat,
            lng: one.lng,
            label: one.placeName || one.title,
          })),
          stop.transitMode,
        )
      : undefined,
  );
  const leg = $derived(
    [
      typeof stop.transitMinutes === 'number' ? duration(stop.transitMinutes) : undefined,
      typeof stop.distanceKm === 'number' ? km(stop.distanceKm) : undefined,
    ]
      .filter(Boolean)
      .join(' · '),
  );
  const short = $derived(stop.transitConflictMinutes ?? 0);
  const times = $derived([stop.arriveTime, stop.departTime].filter(Boolean).join('–'));
</script>

{#if previous !== undefined || leg !== ''}
  <div class="leg" data-testid="trip-leg" data-mode={stop.transitMode}>
    <span class="leg-line" aria-hidden="true"></span>
    <span class="leg-text">
      <span aria-hidden="true">{MODE_MARK[stop.transitMode]}</span>
      <span class="sr-only">{modeName(stop.transitMode)}</span>
      {leg || m.trip_leg_unknown()}
    </span>
    {#if routeUrl}
      <a
        class="leg-tool"
        href={routeUrl}
        target="_blank"
        rel="noopener noreferrer"
        data-testid="trip-leg-route"
      >
        {m.trip_leg_route()}
      </a>
    {/if}
    {#if canEdit && previous && placed(previous) && placed(stop) && stop.transitMode !== 'none'}
      <button
        type="button"
        class="leg-tool"
        disabled={measuring}
        data-testid="trip-leg-measure"
        onclick={() => {
          onMeasure(stop);
        }}
      >
        {measuring ? m.trip_measuring() : m.trip_leg_measure()}
      </button>
    {/if}
  </div>
  {#if short > 0}
    <div class="conflict" role="status" data-testid="trip-conflict">
      <span class="conflict-badge">{m.trip_conflict_short({ minutes: short })}</span>
      {#if canEdit}
        {#each [15, 30] as minutes (minutes)}
          <button
            type="button"
            class="leg-tool"
            data-testid={`trip-shift-${String(minutes)}`}
            onclick={() => {
              onShift(stop, minutes);
            }}
          >
            {m.trip_shift_later({ minutes })}
          </button>
        {/each}
      {/if}
    </div>
  {/if}
{/if}

<article
  class="stop"
  data-selected={selected ? '' : undefined}
  data-stop={stop.id}
  data-testid="trip-stop"
  aria-current={selected ? 'true' : undefined}
>
  <button
    type="button"
    class="stop-main"
    onclick={(event) => {
      onSelect(stop);
      onOpen(stop, event.currentTarget);
    }}
  >
    <span class="stop-number" aria-hidden="true">{circled(number)}</span>
    <span class="stop-body">
      <span class="stop-meta">
        {#if times}<span class="stop-time">{times}</span>{/if}
        {#if typeof stop.stayMinutes === 'number' && stop.stayMinutes > 0}
          <span class="stop-badge">{m.trip_stay({ time: duration(stop.stayMinutes) })}</span>
        {/if}
      </span>
      <span class="stop-title">{stop.title}</span>
      {#if stop.hoursOrReservationWarning}
        <span class="stop-warning" data-testid="trip-stop-warning">
          ⚠ {stop.hoursOrReservationWarning}
        </span>
      {/if}
    </span>
  </button>
  <span class="stop-tools">
    {#if placed(stop)}
      <button
        type="button"
        class="leg-tool"
        data-testid="trip-stop-map"
        onclick={() => {
          onMap(stop);
        }}
      >
        {m.trip_map()}
      </button>
    {/if}
    {#if canEdit}
      <IconButton
        label={m.trip_move_up()}
        disabled={first}
        onclick={() => {
          onMove(stop, -1);
        }}
        data-testid="trip-stop-up"
      >
        <ArrowUpIcon />
      </IconButton>
      <IconButton
        label={m.trip_move_down()}
        disabled={last}
        onclick={() => {
          onMove(stop, 1);
        }}
        data-testid="trip-stop-down"
      >
        <ArrowDownIcon />
      </IconButton>
    {/if}
  </span>
</article>

<style>
  .leg {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
    align-items: center;
    padding: 0.25rem 0 0.25rem 1.25rem;
    font-size: var(--text-sm);
    color: var(--muted-foreground);
    font-variant-numeric: tabular-nums;
  }
  .leg-line {
    align-self: stretch;
    width: 0;
    min-height: 1.5rem;
    margin-inline-end: 0.5rem;
    border-inline-start: 2px dotted var(--border);
  }
  .leg-tool {
    display: inline-flex;
    align-items: center;
    min-height: 2rem;
    padding: 0 0.625rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: var(--text-xs);
    color: var(--foreground);
    text-decoration: none;
    background: var(--background);
  }
  .leg-tool:hover {
    background: var(--accent);
  }
  .leg-tool:focus-visible,
  .stop-main:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .conflict {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
    align-items: center;
    padding: 0 0 0.375rem 2.25rem;
  }
  .conflict-badge {
    padding: 0.125rem 0.5rem;
    border-radius: 999px;
    background: color-mix(in oklab, var(--destructive) 14%, transparent);
    color: var(--destructive);
    font-size: var(--text-xs);
    font-weight: 600;
  }
  .stop {
    display: flex;
    gap: 0.25rem;
    align-items: flex-start;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--card);
    transition: box-shadow 120ms;
  }
  .stop[data-selected] {
    border-color: var(--primary);
    box-shadow: 0 0 0 2px color-mix(in oklab, var(--primary) 30%, transparent);
  }
  .stop-main {
    display: flex;
    flex: 1;
    gap: 0.75rem;
    min-width: 0;
    padding: 0.75rem 0.875rem;
    text-align: start;
  }
  .stop-number {
    font-size: var(--text-xl);
    line-height: 1;
    color: var(--primary);
  }
  .stop-body {
    display: grid;
    gap: 0.25rem;
    min-width: 0;
  }
  .stop-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
    font-size: var(--text-sm);
    color: var(--muted-foreground);
    font-variant-numeric: tabular-nums;
  }
  .stop-badge {
    padding: 0 0.5rem;
    border-radius: 999px;
    background: var(--muted);
    font-size: var(--text-xs);
  }
  .stop-title {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .stop-warning {
    font-size: var(--text-xs);
    color: var(--destructive);
  }
  .stop-tools {
    display: flex;
    flex-wrap: wrap;
    gap: 0.125rem;
    align-items: center;
    justify-content: flex-end;
    padding: 0.5rem 0.5rem 0.5rem 0;
  }
  /* Roomy as the `roomy:` variant is: the density chosen, or a finger where none is. */
  @media (pointer: coarse) {
    :global(html:not([data-density])) .leg-tool {
      min-height: 2.75rem;
    }
  }
  :global([data-density='comfortable']) .leg-tool {
    min-height: 2.75rem;
  }
</style>
