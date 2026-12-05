<!--
  The head of a diary's page: one row holding the day of the year shown
  (`November 21`), the current writing-streak badge beside it, and the controls
  for the day before, today (`aria-current` on the reader's today), the day
  after, and the calendar of written days (`WrittenDays`).
-->
<script lang="ts">
  import { tick, type Snippet } from 'svelte';
  import CalendarIcon from '@lucide/svelte/icons/calendar-days';
  import ChevronLeftIcon from '@lucide/svelte/icons/chevron-left';
  import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
  import FlameIcon from '@lucide/svelte/icons/flame';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { insets } from '$lib/layout/room.svelte.ts';
  import type { CalendarDate } from '$lib/logic/dates.ts';
  import { dateIn, monthDayOf, yearOf, type MonthDay } from '$lib/logic/diary-days.ts';
  import { streakOf } from '$lib/logic/diary-streak.ts';
  import { displayDay } from '$lib/logic/format.ts';
  import type { DiaryCalendar } from '$lib/state/diary-calendar.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Popover from '$lib/ui/popover/index.js';

  import WrittenDays from './WrittenDays.svelte';

  interface Props {
    calendar: DiaryCalendar;
    monthDay: MonthDay;
    today: CalendarDate;
    locale: string;
    /** The first day of the week, 0 for Sunday. */
    weekStart: number;
    onStep: (by: 1 | -1) => void;
    onToday: () => void;
    /** A day was picked, of any year up to today. */
    onPick: (date: CalendarDate) => void;
    /** Currently active editable date on the page, if any (highlights Today when viewing a past year). */
    openDate?: CalendarDate | undefined;
    /** Optional diary volume title rendered only on printed paper (`@media print`). */
    diaryTitle?: string | undefined;
    actions?: Snippet | undefined;
  }

  let {
    calendar,
    monthDay,
    today,
    locale,
    weekStart,
    onStep,
    onToday,
    onPick,
    openDate,
    diaryTitle,
    actions,
  }: Props = $props();

  /** The day of the year shown, written for this leap year: `02-29` is one of them. */
  const shown = $derived(`2000-${monthDay}` as CalendarDate);
  const isTodayDay = $derived(monthDayOf(today) === monthDay);
  const awayFromToday = $derived(!isTodayDay || (openDate !== undefined && openDate !== today));
  let picking = $state(false);
  /**
   * The calendar opens on the day shown in its latest year up to today (last
   * year's while this year's is still to come), or on today where neither
   * year has it (`02-29`): a month whose days can be picked.
   */
  const opening = $derived(
    [yearOf(today), yearOf(today) - 1]
      .map((year) => dateIn(year, monthDay))
      .find((date) => date !== undefined && date <= today) ?? today,
  );
  const streak = $derived(streakOf(calendar.runs, today));

  let picker = $state<HTMLElement | null>(null);

  /** The calendar opens with its day in hand: the one it opens on, else the first of the month. */
  function focusDay(event: Event): void {
    event.preventDefault();
    picker?.querySelector<HTMLElement>('[data-bits-day][tabindex="0"]')?.focus();
    void tick().then(() => {
      if (!picking || !picker) return;
      const target = picker.querySelector<HTMLElement>('[data-bits-day][tabindex="0"]');
      if (target && document.activeElement !== target) target.focus();
    });
  }

  function pick(date: CalendarDate): void {
    picking = false;
    onPick(date);
  }
</script>

{#if diaryTitle}
  <div data-print-document-title data-testid="print-document-title" class="hidden">
    {diaryTitle}
  </div>
{/if}
<header
  class="flex flex-col gap-1.5 border-b pb-3 @columns/pane:flex-row @columns/pane:items-center @columns/pane:justify-between @columns/pane:gap-2"
  data-testid="diary-head"
>
  <div class="flex min-w-0 flex-wrap items-center gap-x-2.5 gap-y-1">
    <h1
      class="min-w-0 truncate text-xl font-semibold tracking-tight @columns/pane:text-2xl"
      data-testid="diary-day"
    >
      {displayDay(shown, locale)}
    </h1>
    {#if calendar.counted && streak.current > 0}
      <p
        class="inline-flex shrink-0 items-center gap-1 rounded-full border bg-muted/50 px-2 py-0.5 text-xs font-medium text-muted-foreground"
        data-testid="diary-streak-badge"
      >
        <FlameIcon class="size-3.5" aria-hidden="true" />
        {m.diary_streak({ count: streak.current })}
      </p>
    {/if}
  </div>
  <div class="flex shrink-0 items-center gap-1">
    {@render actions?.()}
    <IconButton
      label={m.diary_previous_day()}
      data-testid="diary-previous"
      onclick={() => {
        onStep(-1);
      }}
    >
      <ChevronLeftIcon />
    </IconButton>
    <Button
      variant={awayFromToday ? 'secondary' : 'outline'}
      size="sm"
      class={[
        'roomy:min-h-touch',
        awayFromToday && 'border-primary/60 font-semibold text-foreground ring-1 ring-primary/25',
      ]}
      aria-current={!awayFromToday ? 'date' : undefined}
      data-highlighted={awayFromToday ? '' : undefined}
      data-testid="diary-today"
      onclick={onToday}
    >
      {m.diary_today()}
    </Button>
    <IconButton
      label={m.diary_next_day()}
      data-testid="diary-next"
      onclick={() => {
        onStep(1);
      }}
    >
      <ChevronRightIcon />
    </IconButton>
    <Popover.Root
      bind:open={picking}
      onOpenChange={(open: boolean) => {
        if (open) void calendar.showMonth(opening);
      }}
    >
      <Popover.Trigger>
        {#snippet child({ props }: { props: Record<string, unknown> })}
          <IconButton {...props} label={m.diary_pick_day()} data-testid="diary-pick">
            <CalendarIcon />
          </IconButton>
        {/snippet}
      </Popover.Trigger>
      <Popover.Content
        align="end"
        collisionPadding={insets.collisionPadding}
        aria-label={m.diary_pick_day()}
        class="w-auto p-1"
        data-testid="diary-picker"
        bind:ref={picker}
        onOpenAutoFocus={focusDay}
      >
        <WrittenDays {calendar} {streak} {opening} {today} {locale} {weekStart} onPick={pick} />
      </Popover.Content>
    </Popover.Root>
  </div>
</header>
