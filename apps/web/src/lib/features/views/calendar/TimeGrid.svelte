<!--
  Day and week time-grid view (`00:00`–`24:00` scrollable schedule):
  - Sticky header row with day columns + pinned all-day (`Point::Date`) strip.
  - Narrow viewports (`< 34rem`, including 390px phones) automatically adapt
    between 1-day (`day-time`) and 3-day (`week-time`) layouts with an inline
    density switcher.
  - Scrollable 24-hour time grid initialized to `08:00`, displaying a live red
    current-time horizontal bar (`MinuteClock` in the reader's IANA time zone),
    column-packed overlapping timed blocks (`Point::Time`), click/drag slot
    creation, drag-to-move, and bottom-handle drag-to-resize.
-->
<script lang="ts">
  import PlusIcon from '@lucide/svelte/icons/plus';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { CalendarDate, DateValue } from '$lib/logic/dates.ts';
  import {
    displayDay,
    displayDayLong,
    displayDayNumber,
    displayTime,
    displayWeekday,
  } from '$lib/logic/format.ts';
  import type { BoardStore } from '$lib/state/board.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';

  import Bar from './Bar.svelte';
  import TimeGridBlock from './TimeGridBlock.svelte';
  import { dayKeys } from './keys.ts';
  import type { Scale } from './period.svelte.ts';
  import type { Placed } from './placed.ts';
  import type { AllDayPreview, TimeGridPreview } from './time-grid-drag.svelte.ts';
  import { formatHourLabel, formatMinuteLabel } from './time-grid-format.ts';
  import {
    GRID_HEIGHT_PX,
    HOUR_HEIGHT_PX,
    HOURS_PER_DAY,
    INITIAL_SCROLL_HOUR,
    MIN_VISUAL_MINUTES,
    minuteFromOffsetY,
    minutesToPx,
    nowPosition,
    slotRangeFromClick,
    type TimeGridLayout,
  } from './time-grid-layout.ts';

  interface Props {
    days: readonly CalendarDate[];
    scale: Scale;
    narrow: boolean;
    placed: Placed;
    layout: TimeGridLayout;
    today: CalendarDate;
    selected: CalendarDate;
    nowMs: number;
    finger: boolean;
    editable: boolean;
    board: BoardStore;
    fixed?: string;
    cardHref: (cardId: string) => string;
    onOpenCard: (cardId: string) => void;
    onselect: (date: CalendarDate) => void;
    onmoveDay: (by: number) => void;
    onscale: (scale: Scale) => void;
    onCreateAllDay?: (date: CalendarDate) => void;
    onCreateTime?: (date: CalendarDate, value: DateValue) => void;
    onChangeDate?: (cardId: string, host: HTMLElement | undefined) => void;
    preview?: TimeGridPreview;
    allDayPreview?: AllDayPreview;
  }

  let {
    days,
    scale,
    narrow,
    placed,
    layout,
    today,
    selected,
    nowMs,
    finger,
    editable,
    board,
    fixed,
    cardHref,
    onOpenCard,
    onselect,
    onmoveDay,
    onscale,
    onCreateAllDay,
    onCreateTime,
    onChangeDate,
    preview,
    allDayPreview,
  }: Props = $props();

  const uid = $props.id();
  const locale = $derived(placed.locale);
  const timeZone = $derived(placed.regional.timeZone);
  const hourCycle = $derived(placed.regional.hourCycle);
  const hours = Array.from({ length: HOURS_PER_DAY }, (_, hour) => hour);
  const allDayRows = $derived(Math.max(1, layout.allDayLanes));
  const nowPos = $derived(nowPosition(nowMs, days, timeZone));
  const nowLabel = $derived(displayTime(nowMs, { locale, timeZone, hourCycle }));
  const allDayDrop = $derived(allDayPreview?.days);
  const draggingId = $derived(
    preview?.kind === 'move' || preview?.kind === 'resize' ? preview.id : allDayPreview?.id,
  );

  /** Scrolls to 08:00 once when mounted, leaving subsequent scrolling to the reader. */
  function attachScroll(element: HTMLElement): void {
    element.scrollTop = INITIAL_SCROLL_HOUR * HOUR_HEIGHT_PX;
  }

  function handleColumnClick(event: MouseEvent, date: CalendarDate): void {
    if (!onCreateTime || !editable) return;
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest('[data-time-block], [data-time-resize], [data-card-menu], a, button')) {
      return;
    }
    const column = event.currentTarget as HTMLElement;
    const rect = column.getBoundingClientRect();
    const clickMin = minuteFromOffsetY(event.clientY - rect.top, rect.height);
    const range = slotRangeFromClick(date, clickMin, timeZone);
    onCreateTime(date, range.value);
  }

  function previewLabel(active: TimeGridPreview): string {
    if (active.kind === 'resize' && active.endMin === active.startMin) {
      return formatMinuteLabel(active.endMin, locale, hourCycle);
    }
    return m.calendar_timegrid_range({
      start: formatMinuteLabel(active.startMin, locale, hourCycle),
      end: formatMinuteLabel(active.endMin, locale, hourCycle),
    });
  }

  function previewTitle(active: TimeGridPreview): string {
    if (active.kind === 'create') return m.calendar_timegrid_new_card();
    const card = placed.card(active.id);
    return card ? placed.title(card) : '';
  }
</script>

<section
  data-testid="time-grid"
  data-days={days.length}
  aria-label={m.calendar_timegrid_grid()}
  class="flex min-h-0 flex-1 flex-col overflow-x-hidden"
>
  {#if narrow}
    <div
      data-testid="timegrid-density"
      role="group"
      aria-label={m.calendar_timegrid_density()}
      class="flex shrink-0 items-center justify-between gap-2 border-b bg-muted/30 px-2 py-1"
    >
      {#if fixed}
        <p
          id="{uid}-fixed"
          data-testid="dates-fixed"
          class="min-w-0 truncate text-xs text-muted-foreground"
        >
          {fixed}
        </p>
      {:else}
        <span class="truncate text-xs text-muted-foreground">{timeZone}</span>
      {/if}
      <div class="flex shrink-0 rounded-md border bg-background p-0.5">
        <Button
          variant={scale === 'day-time' ? 'secondary' : 'ghost'}
          size="sm"
          aria-pressed={scale === 'day-time'}
          data-density="1"
          class="h-7 px-2.5 text-xs roomy:h-9"
          onclick={() => {
            onscale('day-time');
          }}
        >
          {m.calendar_timegrid_one_day()}
        </Button>
        <Button
          variant={scale === 'week-time' ? 'secondary' : 'ghost'}
          size="sm"
          aria-pressed={scale === 'week-time'}
          data-density="3"
          class="h-7 px-2.5 text-xs roomy:h-9"
          onclick={() => {
            onscale('week-time');
          }}
        >
          {m.calendar_timegrid_three_days()}
        </Button>
      </div>
    </div>
  {:else if fixed}
    <p
      id="{uid}-fixed"
      data-testid="dates-fixed"
      class="shrink-0 border-b px-3 py-1 text-xs text-muted-foreground"
    >
      {fixed}
    </p>
  {/if}

  <div
    data-testid="timegrid-scroll"
    class="relative min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain pb-[calc(var(--fab-room,0px)+var(--safe-bottom))]"
    {@attach attachScroll}
  >
    <!-- Sticky day headers + all-day strip stay pixel-aligned with the scrolling columns. -->
    <div data-testid="timegrid-sticky" class="sticky top-0 z-30 border-b bg-background">
      <div class="flex border-b">
        <div
          aria-hidden="true"
          class="flex w-12 shrink-0 items-end justify-end pr-1.5 pb-1 text-[0.6875rem] text-muted-foreground @columns/pane:w-14"
        >
          <span class="sr-only">{timeZone}</span>
        </div>
        <div
          class="grid min-w-0 flex-1"
          style:grid-template-columns="repeat({days.length}, minmax(0, 1fr))"
        >
          {#each days as date (date)}
            {@const isToday = date === today}
            {@const picked = date === selected}
            <div
              data-day={date}
              class="flex min-w-0 items-center justify-center border-l py-1.5 first:border-l-0"
            >
              <button
                type="button"
                data-day-button
                aria-label={placed.dayName(date, displayDayLong(date, locale))}
                aria-current={isToday ? 'date' : undefined}
                aria-pressed={picked}
                tabindex={picked ? 0 : -1}
                class={[
                  'flex min-w-0 items-center gap-1 rounded-full px-2 py-0.5 text-xs outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring',
                  picked && !isToday && 'bg-muted font-semibold ring-1 ring-input-border',
                ]}
                onclick={() => {
                  onselect(date);
                }}
                onkeydown={(event) => {
                  dayKeys(event, onmoveDay);
                }}
              >
                <span class="truncate text-muted-foreground">{displayWeekday(date, locale)}</span>
                <span
                  class={[
                    'flex size-6 shrink-0 items-center justify-center rounded-full font-medium tabular-nums',
                    isToday && 'bg-primary font-semibold text-primary-foreground',
                  ]}
                >
                  {displayDayNumber(date, locale)}
                </span>
              </button>
            </div>
          {/each}
        </div>
      </div>

      <!-- Fixed all-day (`Point::Date`) strip -->
      <div data-testid="timegrid-allday" class="flex min-h-8">
        <div
          class="flex w-12 shrink-0 items-start justify-end px-1.5 pt-1.5 text-[0.6875rem] text-muted-foreground @columns/pane:w-14"
        >
          <span class="truncate">{m.calendar_timegrid_all_day()}</span>
        </div>
        <div
          class="relative grid max-h-28 min-w-0 flex-1 overflow-y-auto"
          style:grid-template-columns="repeat({days.length}, minmax(0, 1fr))"
          style:grid-template-rows="repeat({allDayRows}, 1.5rem) minmax(0.25rem, auto)"
        >
          {#each days as date, column (date)}
            {@const dropped =
              allDayDrop !== undefined && date >= allDayDrop.first && date <= allDayDrop.last}
            <div
              data-day={date}
              data-drop={dropped ? '' : undefined}
              class={[
                'group/allday relative row-span-full row-start-1 flex min-h-8 min-w-0 items-start justify-end border-l p-0.5 first:border-l-0',
                dropped && 'bg-primary/10 ring-2 ring-primary/60 ring-inset',
              ]}
              style:grid-column={column + 1}
            >
              {#if onCreateAllDay && !finger}
                {@const createAllDay = onCreateAllDay}
                <button
                  type="button"
                  tabindex={-1}
                  aria-hidden="true"
                  data-new-card={date}
                  aria-label={m.calendar_new_card_on({ day: displayDay(date, locale) })}
                  title={m.calendar_new_card_on({ day: displayDay(date, locale) })}
                  class="flex size-5 items-center justify-center rounded-sm text-muted-foreground opacity-0 group-hover/allday:opacity-100 hover:bg-muted hover:text-foreground focus-visible:opacity-100"
                  onclick={() => {
                    createAllDay(date);
                  }}
                >
                  <PlusIcon class="size-3.5" aria-hidden="true" />
                </button>
              {/if}
            </div>
          {/each}

          {#each layout.allDay as segment (segment.id)}
            {@const card = placed.card(segment.id)}
            {#if card}
              <div
                class={[
                  'z-10 min-w-0 self-center py-0.5',
                  segment.fromBefore ? 'pl-0' : 'pl-0.5',
                  segment.toAfter ? 'pr-0' : 'pr-0.5',
                ]}
                style:grid-column="{segment.column + 1} / span {segment.length}"
                style:grid-row={segment.lane + 1}
              >
                <Bar
                  cardId={card.id}
                  title={placed.title(card)}
                  number={card.number}
                  name={placed.name(card)}
                  fromBefore={segment.fromBefore}
                  toAfter={segment.toAfter}
                  pressable={true}
                  href={cardHref(card.id)}
                  onopen={onOpenCard}
                  grips={editable}
                  dragged={draggingId === card.id}
                />
              </div>
            {/if}
          {/each}
        </div>
      </div>
    </div>

    <!-- Scrollable 00:00–24:00 hour grid -->
    <div class="relative flex" style:height="{GRID_HEIGHT_PX}px">
      <div aria-hidden="true" class="relative w-12 shrink-0 select-none @columns/pane:w-14">
        {#each hours as hour (hour)}
          <div
            data-hour={hour}
            class="relative pr-1.5 text-right text-[0.6875rem] leading-none text-muted-foreground tabular-nums"
            style:height="{HOUR_HEIGHT_PX}px"
          >
            <span class={['block', hour === 0 ? 'pt-0.5' : '-translate-y-1/2']}>
              {formatHourLabel(hour, locale, hourCycle)}
            </span>
          </div>
        {/each}
      </div>

      <div class="relative min-w-0 flex-1">
        <div aria-hidden="true" class="pointer-events-none absolute inset-0">
          {#each hours as hour (hour)}
            <div class="relative border-b border-border" style:height="{HOUR_HEIGHT_PX}px">
              <div
                class="absolute inset-x-0 border-b border-dashed border-border/50"
                style:top="{HOUR_HEIGHT_PX / 2}px"
              ></div>
            </div>
          {/each}
        </div>

        <div
          class="relative grid h-full"
          style:grid-template-columns="repeat({days.length}, minmax(0, 1fr))"
        >
          {#each days as date (date)}
            {@const isToday = date === today}
            {@const dayBlocks = layout.byDay.get(date) ?? []}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div
              data-time-column={date}
              data-today={isToday ? '' : undefined}
              class={[
                'relative h-full min-w-0 border-l border-border first:border-l-0',
                isToday && 'bg-muted/20',
                editable && 'cursor-crosshair',
              ]}
              onclick={(event) => {
                handleColumnClick(event, date);
              }}
            >
              {#each dayBlocks as block (`${block.id}:${block.date}`)}
                {@const card = placed.card(block.id)}
                {#if card}
                  <TimeGridBlock
                    {card}
                    {block}
                    {placed}
                    {board}
                    {editable}
                    dragged={draggingId === card.id}
                    href={cardHref(card.id)}
                    describedBy={fixed ? `${uid}-fixed` : undefined}
                    onopen={onOpenCard}
                    {onChangeDate}
                  />
                {/if}
              {/each}

              {#if preview?.date === date}
                <div
                  data-testid="timegrid-preview"
                  data-preview-kind={preview.kind}
                  data-start-min={preview.startMin}
                  data-end-min={preview.endMin}
                  aria-label={preview.kind === 'create'
                    ? m.calendar_timegrid_slot_create({
                        day: displayDay(preview.date, locale),
                        time: previewLabel(preview),
                      })
                    : undefined}
                  aria-hidden={preview.kind !== 'create' ? 'true' : undefined}
                  class="pointer-events-none absolute inset-x-1 z-20 flex flex-col overflow-hidden rounded-sm border border-primary/70 bg-primary/15 px-1.5 py-0.5 text-xs text-foreground shadow-sm"
                  style:top="{minutesToPx(preview.startMin)}px"
                  style:height="{Math.min(
                    GRID_HEIGHT_PX - minutesToPx(preview.startMin),
                    minutesToPx(Math.max(MIN_VISUAL_MINUTES, preview.endMin - preview.startMin)),
                  )}px"
                >
                  <span class="truncate font-medium">{previewTitle(preview)}</span>
                  <span class="truncate text-[0.6875rem] text-muted-foreground tabular-nums">
                    {previewLabel(preview)}
                  </span>
                </div>
              {/if}

              {#if nowPos?.date === date}
                <div
                  data-testid="timegrid-now"
                  data-minute={nowPos.minute}
                  aria-label={m.calendar_timegrid_now({ time: nowLabel })}
                  class="pointer-events-none absolute inset-x-0 z-20 flex items-center"
                  style:top="{minutesToPx(nowPos.minute)}px"
                >
                  <span class="-ml-1 size-2 shrink-0 rounded-full bg-destructive"></span>
                  <span class="h-0.5 flex-1 bg-destructive"></span>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    </div>
  </div>
</section>
