<!--
  "Change date" of a card on the calendar: a month of days to pick its new
  first day from, plus an All-day / Timed mode switcher with start and end
  wall-clock times (`TimeFields`). Picking a day without touching the time
  controls moves the card whole in one step (keeping its length and time of
  day); toggling All-day <-> Timed or adjusting times commits in one undoable
  update on Apply.
-->
<script lang="ts">
  import { parseDate, type DateValue as PickedDay } from '@internationalized/date';
  import { tick, untrack } from 'svelte';

  import TimeFields from '$lib/components/properties/parts/TimeFields.svelte';
  import BottomSheet from '$lib/components/sheet/BottomSheet.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { insets } from '$lib/layout/room.svelte.ts';
  import { movedValue } from '$lib/logic/calendar.ts';
  import {
    DEFAULT_HOUR,
    hasTime,
    instantOfWallTime,
    occurrenceOf,
    withDay,
    withTime,
    withTimeOfDay,
    withoutTime,
  } from '$lib/logic/date-entry.ts';
  import {
    addDays,
    dateOfInstant,
    daysBetween,
    endOfDay,
    type CalendarDate,
    type DateValue,
  } from '$lib/logic/dates.ts';
  import { displayDay, displayDayLong } from '$lib/logic/format.ts';
  import {
    cardProperty,
    parseDateValue,
    type Card,
    type PropertyTemplate,
  } from '$lib/logic/wire.ts';
  import type { BoardStore } from '$lib/state/board.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Calendar, Day as CalendarDay } from '$lib/ui/calendar/index.js';
  import * as Popover from '$lib/ui/popover/index.js';

  import type { Placed } from './placed.ts';
  import { DEFAULT_DURATION_MS, MIN_DURATION_MINUTES } from './time-grid-layout.ts';
  import { moveCard, writeDateValue } from './write.ts';

  interface Props {
    /** The card whose date is being changed. Bindable: none once closed. */
    cardId: string | undefined;
    open: boolean;
    board: BoardStore;
    placed: Placed;
    /** The date property the calendar is placed by; the picker is for nothing else. */
    template: PropertyTemplate | undefined;
    /** The card's line or block still on screen, which the popover hangs by. */
    line?: HTMLElement | null;
    /** The calendar's picked day: where the popover hangs, and the month a card without a date starts at. */
    selected: CalendarDate;
    today: CalendarDate;
    sheet: boolean;
    /** The board kept the card's move to a day: the calendar goes there. */
    onmoved: (date: CalendarDate) => void;
    /** Closed. `dated`: the card has a date now, else the focus goes back to "No date". */
    onclosed: (dated: boolean) => void;
  }

  let {
    cardId = $bindable(),
    open = $bindable(),
    board,
    placed,
    template,
    line,
    selected,
    today,
    sheet,
    onmoved,
    onclosed,
  }: Props = $props();

  const uid = $props.id();
  const MIN_MS = MIN_DURATION_MINUTES * 60_000;
  /** Said to a screen reader once a card has moved. */
  let announced = $state('');
  let writing = $state(0);
  let box = $state<HTMLElement | null>(null);
  /** Session key (`cardId:templateId`) whose time/mode draft was edited in this open session. */
  let editedFor = $state<string | undefined>(undefined);

  const card = $derived(cardId === undefined ? undefined : placed.card(cardId));
  const span = $derived(cardId === undefined ? undefined : placed.span(cardId));
  const locale = $derived(placed.locale);
  const zone = $derived(placed.regional.timeZone);
  const hourCycle = $derived(placed.regional.hourCycle);
  const storedValue = $derived<DateValue>(
    card && template?.type === 'date' ? parseDateValue(cardProperty(card, template.id)) : {},
  );

  // Explicit `$state` draft initialized once per `(open, cardId, template.id)` session so
  // unrelated WebSocket/board updates rebuilding `Placed`/`Span` never wipe edits.
  let timeOn = $state(false);
  let draftDay = $state<CalendarDate | undefined>(undefined);
  let startInstant = $state(0);
  let endInstant = $state(0);
  /** True only when the card/mode genuinely spans multiple days beyond midnight. */
  let multiDayEnd = false;
  const sessionKey = $derived(
    open && cardId !== undefined && template?.type === 'date' ? `${cardId}:${template.id}` : '',
  );
  let initializedSession = '';
  let sessionTemplateId = '';

  $effect.pre(() => {
    const key = sessionKey;
    if (key === initializedSession) return;
    initializedSession = key;
    sessionTemplateId = key ? untrack(() => (template?.type === 'date' ? template.id : '')) : '';
    if (!key) {
      editedFor = undefined;
      return;
    }
    untrack(() => {
      const currentValue = storedValue;
      const baseDay = span?.first ?? selected;
      timeOn = hasTime(currentValue);
      draftDay = span?.first;
      const start =
        currentValue.from?.instant ??
        instantOfWallTime({ date: baseDay, hour: DEFAULT_HOUR, minute: 0 }, zone);
      const explicitEnd =
        currentValue.to?.instant !== undefined && currentValue.to.instant > start
          ? currentValue.to.instant
          : undefined;
      startInstant = start;
      endInstant = explicitEnd ?? start + DEFAULT_DURATION_MS;
      multiDayEnd =
        explicitEnd !== undefined && explicitEnd > endOfDay(dateOfInstant(start, zone), zone);
      editedFor = undefined;
    });
  });

  const dirty = $derived(open && sessionKey !== '' && editedFor === sessionKey);

  const title = $derived.by(() => {
    const name = card ? placed.title(card) : '';
    return span
      ? m.calendar_change_date_of({ title: name })
      : m.calendar_set_date_of({ title: name });
  });
  const hint = $derived.by(() => {
    if (!card || !span) return m.calendar_set_hint({ property: template?.name ?? '' });
    const days = placed.range(card) ?? displayDay(span.first, locale);
    const time = placed.time(card);
    return m.calendar_move_hint({
      days: time ? m.calendar_time_title({ time, title: days }) : days,
    });
  });
  const anchor = $derived(
    line ??
      (span
        ? `[data-testid="calendar"] [data-day="${selected}"]`
        : '[data-testid="calendar-undated"]'),
  );
  const weekStartsOn = $derived((placed.regional.weekStart % 7) as 0 | 1 | 2 | 3 | 4 | 5 | 6);
  const pickedValue = $derived(draftDay ? parseDate(draftDay) : undefined);
  const initialPlaceholder = $derived(parseDate(draftDay ?? span?.first ?? selected));

  function setTimeMode(timed: boolean): void {
    if (!sessionKey || timeOn === timed) return;
    editedFor = sessionKey;
    const baseDay = draftDay ?? span?.first ?? selected;
    draftDay = baseDay;
    timeOn = timed;
    if (!timed) {
      multiDayEnd = false;
      return;
    }
    const converted = withTime(movedValue(storedValue, baseDay, zone), zone);
    const start =
      converted.from?.instant ??
      instantOfWallTime({ date: baseDay, hour: DEFAULT_HOUR, minute: 0 }, zone);
    const explicitEnd =
      converted.to?.instant !== undefined && converted.to.instant > start
        ? converted.to.instant
        : undefined;
    startInstant = start;
    endInstant = explicitEnd ?? start + DEFAULT_DURATION_MS;
    multiDayEnd =
      explicitEnd !== undefined && explicitEnd > endOfDay(dateOfInstant(start, zone), zone);
  }

  function updateStartTime(hour: number, minute: number): void {
    if (!sessionKey) return;
    editedFor = sessionKey;
    draftDay ??= span?.first ?? selected;
    const duration = Math.max(MIN_MS, endInstant - startInstant);
    const nextStart = withTimeOfDay(startInstant, hour, minute, zone);
    startInstant = nextStart;
    if (endInstant <= nextStart) endInstant = nextStart + duration;
  }

  function updateEndTime(hour: number, minute: number): void {
    if (!sessionKey) return;
    editedFor = sessionKey;
    draftDay ??= span?.first ?? selected;
    const startDay = dateOfInstant(startInstant, zone);
    const endDay = multiDayEnd ? dateOfInstant(endInstant, zone) : startDay;
    const occurrence =
      occurrenceOf(endInstant, zone) === 'later' ||
      (!multiDayEnd && occurrenceOf(startInstant, zone) === 'later')
        ? 'later'
        : 'earlier';
    const nextEnd = instantOfWallTime({ date: endDay, hour, minute }, zone, occurrence);
    endInstant = nextEnd > startInstant ? nextEnd : startInstant + MIN_MS;
  }

  function shiftDraftToDay(date: CalendarDate): void {
    const previous = draftDay ?? span?.first ?? selected;
    const deltaDays = daysBetween(previous, date);
    draftDay = date;
    if (!timeOn) return;
    const duration = Math.max(MIN_MS, endInstant - startInstant);
    const nextStart =
      withDay({ instant: startInstant }, date, zone).instant ??
      instantOfWallTime({ date, hour: DEFAULT_HOUR, minute: 0 }, zone);
    const nextEndDay = addDays(dateOfInstant(endInstant, zone), deltaDays);
    const shiftedEnd =
      withDay({ instant: endInstant }, nextEndDay, zone).instant ?? nextStart + duration;
    startInstant = nextStart;
    endInstant = shiftedEnd > nextStart ? shiftedEnd : nextStart + duration;
  }

  /**
   * A day was picked. While no time/mode edit is active, picking a day moves
   * the card immediately and closes; once time/mode has been edited, picking a
   * day updates the draft until Apply is pressed.
   */
  function pick(picked: PickedDay | undefined): void {
    if (!board.canEdit) {
      open = false;
      if (sheet) closed();
      return;
    }
    const date = picked?.toString() as CalendarDate | undefined;
    if (dirty) {
      if (date !== undefined) shiftDraftToDay(date);
      return;
    }
    if (date === undefined && !span) return;
    open = false;
    if (
      card &&
      date !== undefined &&
      date !== span?.first &&
      template?.type === 'date' &&
      template.id === sessionTemplateId
    ) {
      void commitMove(card, template, date);
    }
    if (sheet) closed();
  }

  function applyDraft(): void {
    if (!board.canEdit || !card || template?.type !== 'date' || template.id !== sessionTemplateId) {
      open = false;
      if (sheet) closed();
      return;
    }
    const targetDay = draftDay ?? span?.first ?? selected;
    const nextValue: DateValue = timeOn
      ? {
          from: { instant: startInstant },
          to: { instant: Math.max(startInstant + MIN_MS, endInstant) },
        }
      : withoutTime(movedValue(storedValue, targetDay, zone), zone);
    open = false;
    void commitValue(card, template, targetDay, nextValue);
    if (sheet) closed();
  }

  async function commitMove(
    moving: Card,
    property: PropertyTemplate,
    date: CalendarDate,
  ): Promise<void> {
    announced = '';
    writing += 1;
    let kept: boolean;
    try {
      kept = await moveCard(board, moving, property, date, zone);
    } finally {
      writing -= 1;
    }
    if (!kept) return;
    onmoved(date);
    announced = m.calendar_moved({
      title: placed.title(moving),
      day: displayDayLong(date, locale),
    });
  }

  async function commitValue(
    moving: Card,
    property: PropertyTemplate,
    date: CalendarDate,
    value: DateValue,
  ): Promise<void> {
    announced = '';
    writing += 1;
    let kept: boolean;
    try {
      kept = await writeDateValue(board, moving, property, value);
    } finally {
      writing -= 1;
    }
    if (!kept) return;
    onmoved(date);
    announced = m.calendar_moved({
      title: placed.title(moving),
      day: displayDayLong(date, locale),
    });
  }

  function closed(): void {
    const id = cardId;
    editedFor = undefined;
    cardId = undefined;
    onclosed(id !== undefined && placed.span(id) !== undefined);
  }

  function queryDay(day: CalendarDate): HTMLElement | null {
    return (
      box?.querySelector<HTMLElement>(`[data-bits-day][data-value="${day}"]`) ??
      box?.querySelector<HTMLElement>('[data-bits-day][tabindex="0"]') ??
      null
    );
  }

  /** The focus goes to the card's day, or for a card without one to the calendar's picked day. */
  function focusDay(event: Event): void {
    event.preventDefault();
    queryDay(span?.first ?? selected)?.focus();
    void tick().then(() => {
      if (!open || !box) return;
      const target = queryDay(span?.first ?? selected);
      if (target && document.activeElement !== target) target.focus();
    });
  }

  const NOT_TODAY =
    '[&[data-today]:not([data-selected])]:bg-transparent [&[data-today]:not([data-selected])]:text-inherit';
  const TODAY =
    'font-semibold not-data-selected:bg-accent not-data-selected:text-accent-foreground';
</script>

<p
  class="sr-only"
  role="status"
  data-testid="calendar-status"
  data-settling={writing > 0 ? '' : undefined}
>
  {announced}
</p>

{#snippet picker()}
  <div data-testid="day-picker" class="flex flex-col gap-1 p-1">
    <p id="{uid}-hint" class="max-w-72 px-2 pt-1 text-xs text-muted-foreground">{hint}</p>
    <Calendar
      type="single"
      bind:value={() => pickedValue, pick}
      placeholder={initialPlaceholder}
      {locale}
      {weekStartsOn}
      fixedWeeks
      calendarLabel={title}
      aria-describedby="{uid}-hint"
      class="mx-auto bg-transparent p-1 roomy:[--cell-size:var(--spacing-touch)]"
    >
      {#snippet day({ day: cell }: { day: PickedDay })}
        <CalendarDay class={cell.toString() === today ? TODAY : NOT_TODAY} />
      {/snippet}
    </Calendar>

    {#if template?.type === 'date'}
      <div class="flex flex-col gap-1.5 border-t px-1 pt-1.5 pb-1">
        <div
          role="group"
          aria-label={m.calendar_timegrid_mode()}
          data-testid="day-picker-mode"
          class="grid grid-cols-2 rounded-md border p-0.5"
        >
          <Button
            variant={!timeOn ? 'secondary' : 'ghost'}
            size="sm"
            aria-pressed={!timeOn}
            data-testid="day-picker-mode-allday"
            class="h-7 text-xs roomy:h-9"
            onclick={() => {
              setTimeMode(false);
            }}
          >
            {m.calendar_timegrid_all_day()}
          </Button>
          <Button
            variant={timeOn ? 'secondary' : 'ghost'}
            size="sm"
            aria-pressed={timeOn}
            data-testid="day-picker-mode-timed"
            class="h-7 text-xs roomy:h-9"
            onclick={() => {
              setTimeMode(true);
            }}
          >
            {m.calendar_timegrid_timed()}
          </Button>
        </div>

        {#if timeOn}
          <TimeFields
            label={m.property_date_start_time()}
            instant={startInstant}
            timeZone={zone}
            {hourCycle}
            {locale}
            onChange={updateStartTime}
          />
          <TimeFields
            label={m.property_date_end_time()}
            instant={endInstant}
            timeZone={zone}
            {hourCycle}
            {locale}
            onChange={updateEndTime}
          />
          <p class="px-2 text-xs text-muted-foreground">
            {m.property_date_time_zone({ timeZone: zone })}
          </p>
        {/if}

        {#if dirty}
          <div class="flex justify-end px-1 pt-0.5">
            <Button
              size="sm"
              data-testid="day-picker-apply"
              class="h-8 px-3 roomy:h-touch"
              onclick={applyDraft}
            >
              {m.calendar_timegrid_apply()}
            </Button>
          </div>
        {/if}
      </div>
    {/if}
  </div>
{/snippet}

{#if cardId !== undefined}
  {#if sheet}
    <BottomSheet
      bind:open
      {title}
      onOpenChange={(next: boolean) => {
        if (!next) closed();
      }}
    >
      {@render picker()}
    </BottomSheet>
  {:else}
    <Popover.Root bind:open>
      <Popover.Content
        bind:ref={box}
        customAnchor={anchor}
        side={line ? 'bottom' : 'right'}
        align="start"
        collisionPadding={insets.collisionPadding}
        aria-label={title}
        class="max-h-[calc(100dvh-1rem)] w-auto max-w-[calc(100vw-1rem-var(--safe-left)-var(--safe-right))] overflow-y-auto p-0"
        onOpenAutoFocus={focusDay}
        onCloseAutoFocus={(event: Event) => {
          event.preventDefault();
          closed();
        }}
      >
        {@render picker()}
      </Popover.Content>
    </Popover.Root>
  {/if}
{/if}
