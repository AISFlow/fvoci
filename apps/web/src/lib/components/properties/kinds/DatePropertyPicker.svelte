<!--
  Popover/sheet body for `DateProperty`: typed date inputs, single or range
  calendar with reader-timezone today highlighting, optional wall-clock time
  fields, range/time toggles, optional recurrence slot (`extra`), and
  Today/Clear actions.
-->
<script lang="ts">
  import type { DateValue as PickedDay } from '@internationalized/date';
  import type { Snippet } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { typedDateText } from '$lib/logic/date-entry.ts';
  import type { CalendarDate } from '$lib/logic/dates.ts';
  import type { Regional } from '$lib/logic/regional.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Calendar, Day as CalendarDay } from '$lib/ui/calendar/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Day as RangeCalendarDay, RangeCalendar } from '$lib/ui/range-calendar/index.js';
  import { Switch } from '$lib/ui/switch/index.js';

  import TimeFields from '../parts/TimeFields.svelte';

  import type { DatePickerDraft } from './date-picker-draft.svelte.ts';

  interface Props {
    picker: DatePickerDraft;
    name: string;
    locale: string;
    regional: Regional;
    mixed: boolean;
    extra: Snippet | undefined;
  }

  let { picker, name, locale, regional, mixed, extra }: Props = $props();

  const zone = $derived(regional.timeZone);
  const weekStartsOn = $derived((regional.weekStart % 7) as 0 | 1 | 2 | 3 | 4 | 5 | 6);

  // The calendar marks the day of the device as today. The reader's today is
  // the day of their account's time zone, so the calendar's own mark is
  // undone and the reader's day is marked instead.
  const NOT_TODAY =
    '[&[data-today]:not([data-selected])]:bg-transparent [&[data-today]:not([data-selected])]:text-inherit';
  const TODAY =
    'font-semibold not-data-selected:bg-accent not-data-selected:text-accent-foreground';
  const calendarClass =
    'mx-auto bg-transparent p-1 group-data-[presentation=sheet]/surface:[--cell-size:var(--spacing-touch)]';
  const rowClass =
    'flex min-h-8 items-center justify-between gap-2 px-2 text-sm group-data-[presentation=sheet]/surface:min-h-touch';
</script>

<div class="flex flex-col gap-1.5 p-1" data-slot="date-picker">
  <div class="flex gap-1.5">
    <Input
      bind:value={picker.fromText}
      aria-label={picker.rangeOn ? m.property_date_start() : name}
      placeholder={typedDateText('2000-12-31' as CalendarDate, locale)}
      inputmode="numeric"
      autocomplete="off"
      enterkeyhint="done"
      class="group-data-[presentation=sheet]/surface:h-touch"
      onblur={picker.typeFrom}
      onkeydown={(event: KeyboardEvent) => {
        picker.typedKeys(
          event,
          picker.typeFrom,
          picker.fromText !== picker.canonical(picker.fromDay),
        );
      }}
    />
    {#if picker.rangeOn}
      <Input
        bind:value={picker.toText}
        aria-label={m['DateRange.endDate']()}
        placeholder={typedDateText('2000-12-31' as CalendarDate, locale)}
        inputmode="numeric"
        autocomplete="off"
        enterkeyhint="done"
        class="group-data-[presentation=sheet]/surface:h-touch"
        onblur={picker.typeTo}
        onkeydown={(event: KeyboardEvent) => {
          picker.typedKeys(event, picker.typeTo, picker.toText !== picker.canonical(picker.toDay));
        }}
      />
    {/if}
  </div>

  {#if picker.rangeOn}
    <RangeCalendar
      bind:value={() => picker.pickedRange, picker.setPickedRange}
      bind:placeholder={picker.month}
      {locale}
      {weekStartsOn}
      fixedWeeks
      calendarLabel={name}
      class={calendarClass}
    >
      {#snippet day({ day: cell }: { day: PickedDay })}
        {@const isToday = cell.toString() === picker.today}
        <RangeCalendarDay
          data-reader-today={isToday ? '' : undefined}
          class={isToday ? TODAY : NOT_TODAY}
        />
      {/snippet}
    </RangeCalendar>
  {:else}
    <Calendar
      type="single"
      bind:value={() => picker.pickedDay, picker.setPickedDay}
      bind:placeholder={picker.month}
      {locale}
      {weekStartsOn}
      fixedWeeks
      preventDeselect
      calendarLabel={name}
      class={calendarClass}
    >
      {#snippet day({ day: cell }: { day: PickedDay })}
        {@const isToday = cell.toString() === picker.today}
        <CalendarDay
          data-reader-today={isToday ? '' : undefined}
          class={isToday ? TODAY : NOT_TODAY}
        />
      {/snippet}
    </Calendar>
  {/if}

  {#if picker.timeOn && picker.draft.from?.instant !== undefined}
    <TimeFields
      label={picker.rangeOn ? m.property_date_start_time() : m.property_date_time()}
      instant={picker.draft.from.instant}
      timeZone={zone}
      hourCycle={regional.hourCycle}
      {locale}
      onChange={(hour: number, minute: number) => {
        picker.setTime('from', hour, minute);
      }}
    />
    {#if picker.rangeOn && picker.draft.to?.instant !== undefined}
      <TimeFields
        label={m.property_date_end_time()}
        instant={picker.draft.to.instant}
        timeZone={zone}
        hourCycle={regional.hourCycle}
        {locale}
        onChange={(hour: number, minute: number) => {
          picker.setTime('to', hour, minute);
        }}
      />
    {/if}
  {/if}
  {#if picker.timeOn}
    <p class="px-2 text-xs text-muted-foreground" data-slot="time-zone">
      {m.property_date_time_zone({ timeZone: zone })}
    </p>
  {/if}

  <hr class="border-border" />
  <label class={rowClass}>
    <span>{m['DateRange.endDate']()}</span>
    <Switch
      aria-label={m['DateRange.endDate']()}
      bind:checked={() => picker.rangeOn, picker.toggleRange}
    />
  </label>
  <label class={rowClass}>
    <span>{m.property_date_include_time()}</span>
    <Switch
      aria-label={m.property_date_include_time()}
      bind:checked={() => picker.timeOn, picker.toggleTime}
    />
  </label>
  {#if extra}
    <hr class="border-border" />
    {@render extra()}
  {/if}
  <hr class="border-border" />
  <div class="flex justify-between gap-1">
    <Button
      variant="ghost"
      class="group-data-[presentation=sheet]/surface:min-h-touch"
      onclick={picker.pickToday}
    >
      {m['DateRange.today']()}
    </Button>
    <Button
      variant="ghost"
      class="group-data-[presentation=sheet]/surface:min-h-touch"
      disabled={!picker.draft.from && !mixed}
      onclick={picker.clear}
    >
      {m['DateRange.clear']()}
    </Button>
  </div>
</div>
