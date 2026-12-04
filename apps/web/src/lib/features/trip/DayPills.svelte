<!--
  The days of a trip as a row of pills that stays at the top while the plan
  scrolls: `전체 보기`, then `Day 1 · 5/1` and on. Pressed, a pill shows that
  day alone (and the map fits it).
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { shortDate } from '$lib/logic/trip-timeline.ts';

  interface Props {
    days: readonly string[];
    /** A day's number in the trip (`dayNumbering`). */
    numberOf: (day: string) => number;
    /** The day shown, or undefined for all of them. */
    shown: string | undefined;
    onShow: (day: string | undefined) => void;
  }

  let { days, numberOf, shown, onShow }: Props = $props();
</script>

<div class="day-pills" role="toolbar" aria-label={m.trip_days()} data-testid="trip-day-pills">
  <button
    type="button"
    class="day-pill"
    aria-pressed={shown === undefined}
    data-testid="trip-day-all"
    onclick={() => {
      onShow(undefined);
    }}
  >
    {m.trip_all_days()}
  </button>
  {#each days as day (day)}
    <button
      type="button"
      class="day-pill"
      aria-pressed={shown === day}
      data-testid="trip-day-pill"
      data-day={day}
      onclick={() => {
        onShow(day);
      }}
    >
      {m.trip_day_label({ number: numberOf(day), date: shortDate(day) })}
    </button>
  {/each}
</div>

<style>
  .day-pills {
    position: sticky;
    top: 0;
    z-index: 5;
    display: flex;
    gap: 0.375rem;
    padding: 0.5rem 1rem;
    overflow-x: auto;
    scrollbar-width: none;
    background: var(--background);
    border-bottom: 1px solid var(--border);
  }
  .day-pill {
    flex: none;
    min-height: 2.25rem;
    padding: 0 0.875rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .day-pill[aria-pressed='true'] {
    background: var(--primary);
    color: var(--primary-foreground);
    border-color: var(--primary);
  }
  .day-pill:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  /* Roomy as the `roomy:` variant is: the density chosen, or a finger where none is. */
  :global([data-density='comfortable']) .day-pill {
    min-height: 2.75rem;
  }
  @media (pointer: coarse) {
    :global(html:not([data-density])) .day-pill {
      min-height: 2.75rem;
    }
  }
</style>
