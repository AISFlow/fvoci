<!--
  Each day on one line: `Day 1 · 5/1 — ① 성산 → ② 섭지코지 · 🚗 2시간 · 150 km`.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { circled, shortDate, type DayItem } from '$lib/logic/trip-timeline.ts';
  import type { TripDaySummary } from '$lib/state/trip-types.ts';

  import { duration, km } from './trip-format.ts';

  interface Props {
    days: readonly string[];
    /** A day's number in the trip (`dayNumbering`). */
    numberOf: (day: string) => number;
    items: ReadonlyMap<string, readonly DayItem[]>;
    summaries: readonly TripDaySummary[];
  }

  let { days, numberOf, items, summaries }: Props = $props();

  function lineOf(day: string): string {
    const stops = (items.get(day) ?? []).flatMap((item) =>
      item.kind === 'stop' ? [`${circled(item.number)} ${item.stop.title}`] : [],
    );
    return stops.length > 0 ? stops.join(' → ') : m.trip_day_free();
  }
</script>

<ol class="lines" data-testid="trip-one-line-list">
  {#each days as day (day)}
    {@const summary = summaries.find((one) => one.dayDate === day)}
    <li class="line" data-testid="trip-one-line-day">
      <strong class="line-day">
        {m.trip_day_label({ number: numberOf(day), date: shortDate(day) })}
      </strong>
      <span class="line-stops">{lineOf(day)}</span>
      {#if summary && summary.totalTransitMinutes > 0}
        <span class="line-sum">
          🚗 {duration(summary.totalTransitMinutes)} · {km(summary.totalDistanceKm)}
        </span>
      {/if}
    </li>
  {/each}
</ol>

<style>
  .lines {
    display: grid;
    gap: 0.25rem;
    padding: 1rem;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
    align-items: baseline;
    padding: 0.625rem 0.75rem;
    border-radius: var(--radius-md);
    background: var(--card);
    border: 1px solid var(--border);
    font-variant-numeric: tabular-nums;
  }
  .line-day {
    white-space: nowrap;
  }
  .line-stops {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .line-sum {
    font-size: var(--text-sm);
    color: var(--muted-foreground);
  }
</style>
