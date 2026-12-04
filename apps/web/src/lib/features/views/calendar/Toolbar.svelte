<!--
  The row above the grid: back and on by one period, today, and the period in
  view. Between the title and "No date", the scale switcher offers Month, Week,
  Week time grid, and Day time grid on wide panes; on narrow panes (including
  390px phones), compact icon buttons switch between Month/Week and the
  adaptive 3-day / 1-day time grid without overflowing.
-->
<script lang="ts">
  import CalendarDaysIcon from '@lucide/svelte/icons/calendar-days';
  import CalendarOffIcon from '@lucide/svelte/icons/calendar-off';
  import CalendarRangeIcon from '@lucide/svelte/icons/calendar-range';
  import ChevronLeftIcon from '@lucide/svelte/icons/chevron-left';
  import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
  import ClockIcon from '@lucide/svelte/icons/clock';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  import { isTimeGrid, type Scale } from './period.svelte.ts';

  interface Props {
    /** The name of the month, week, 3-day span, or day in view. */
    title: string;
    scale: Scale;
    narrow?: boolean;
    onscale: (scale: Scale) => void;
    onstep: (by: number) => void;
    ontoday: () => void;
    /** How many cards have no date, whether their list is open, and what opens it. */
    undated: number;
    undatedOpen: boolean;
    onundated: () => void;
    /** "No date" itself, for the focus to come back to. Bindable. */
    undatedButton?: HTMLElement | null;
  }

  let {
    title,
    scale,
    narrow = false,
    onscale,
    onstep,
    ontoday,
    undated,
    undatedOpen,
    onundated,
    undatedButton = $bindable(null),
  }: Props = $props();

  const week = $derived(scale === 'week');
  const timeGrid = $derived(isTimeGrid(scale));
  const SCALES = [
    { id: 'month', label: () => m['calendar.month']() },
    { id: 'week', label: () => m['calendar.week']() },
    { id: 'week-time', label: () => m.calendar_timegrid_week() },
    { id: 'day-time', label: () => m.calendar_timegrid_day() },
  ] as const;

  const prevLabel = $derived.by(() => {
    if (scale === 'day-time') return m.calendar_timegrid_previous_day();
    if (scale === 'week-time') {
      return narrow ? m.calendar_timegrid_previous_3days() : m.calendar_previous_week();
    }
    return week ? m.calendar_previous_week() : m.calendar_previous_month();
  });

  const nextLabel = $derived.by(() => {
    if (scale === 'day-time') return m.calendar_timegrid_next_day();
    if (scale === 'week-time') {
      return narrow ? m.calendar_timegrid_next_3days() : m.calendar_next_week();
    }
    return week ? m.calendar_next_week() : m.calendar_next_month();
  });

  const timeGridToggleLabel = $derived.by(() => {
    if (!timeGrid) return m.calendar_timegrid_show();
    return scale === 'week-time' ? m.calendar_timegrid_day() : m.calendar_timegrid_three_days();
  });

  function toggleTimeGrid(): void {
    if (!timeGrid) onscale('week-time');
    else onscale(scale === 'week-time' ? 'day-time' : 'week-time');
  }
</script>

<div
  data-testid="calendar-toolbar"
  class="flex h-12 shrink-0 items-center gap-0.5 border-b px-1.5 @columns/pane:px-3"
>
  <IconButton
    label={prevLabel}
    data-testid="calendar-previous"
    onclick={() => {
      onstep(-1);
    }}
  >
    <ChevronLeftIcon />
  </IconButton>
  <IconButton
    label={nextLabel}
    data-testid="calendar-next"
    onclick={() => {
      onstep(1);
    }}
  >
    <ChevronRightIcon />
  </IconButton>
  <Button
    variant="outline"
    data-testid="calendar-today"
    class="roomy:h-touch roomy:px-3"
    onclick={ontoday}
  >
    {m.calendar_today()}
  </Button>
  <h2
    data-testid="calendar-period"
    aria-live="polite"
    class="ml-2 min-w-0 truncate font-semibold @columns/pane:text-lg"
  >
    {title}
  </h2>
  <div class="min-w-1 flex-1"></div>
  <div
    role="group"
    aria-label={m.calendar_scale()}
    data-testid="calendar-scale"
    class="mr-1 hidden shrink-0 rounded-md border p-0.5 @columns/pane:flex roomy:border-0 roomy:p-0"
  >
    {#each SCALES as choice (choice.id)}
      <Button
        variant={scale === choice.id ? 'secondary' : 'ghost'}
        size="sm"
        aria-pressed={scale === choice.id}
        data-scale={choice.id}
        class="h-7 px-2 roomy:h-touch roomy:px-2"
        onclick={() => {
          onscale(choice.id);
        }}
      >
        {choice.label()}
      </Button>
    {/each}
  </div>
  <IconButton
    label={week || timeGrid ? m.calendar_show_month() : m.calendar_show_week()}
    data-testid="calendar-scale-toggle"
    class="shrink-0 @columns/pane:hidden"
    onclick={() => {
      onscale(week || timeGrid ? 'month' : 'week');
    }}
  >
    {#if week || timeGrid}<CalendarDaysIcon />{:else}<CalendarRangeIcon />{/if}
  </IconButton>
  <IconButton
    label={timeGridToggleLabel}
    data-testid="calendar-timegrid-toggle"
    class={['shrink-0 @columns/pane:hidden', timeGrid && 'bg-secondary text-secondary-foreground']}
    onclick={toggleTimeGrid}
  >
    <ClockIcon />
  </IconButton>
  <Button
    bind:ref={undatedButton}
    variant="ghost"
    aria-label={m.calendar_undated_count({ count: undated })}
    aria-expanded={undatedOpen}
    data-testid="calendar-undated"
    class="shrink-0 gap-1.5 px-2 roomy:h-touch roomy:min-w-touch"
    onclick={onundated}
  >
    <CalendarOffIcon />
    <span class="hidden @view-row/pane:inline">{m.calendar_undated()}</span>
    <span
      class="inline-flex h-4.5 min-w-4.5 items-center justify-center rounded-full bg-muted px-1 text-[0.6875rem] leading-none font-semibold ring-1 ring-input-border"
    >
      {undated}
    </span>
  </Button>
</div>
