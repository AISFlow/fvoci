<!--
  How a card repeats, chosen under its due date: presets (daily, weekly,
  biweekly, monthly, yearly) or custom interval/anchor, optional weekdays for
  weekly rules, inclusive `until` date, and completion mode (`spawn_next` vs
  `advance_due`), with a live localized summary and clear action.

  Only a board with a rule of done and a due date property lets a card
  repeat: elsewhere the choices are off and the fields say where to set
  them; a card that repeats there already can still be made to stop.
-->
<script lang="ts">
  import XIcon from '@lucide/svelte/icons/x';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { parseCalendarDate, type CalendarDate } from '$lib/logic/dates.ts';
  import {
    anew,
    choiceOf,
    modeOf,
    MOST_PERIODS,
    RECURRENCE_CHOICES,
    RECURRENCE_MODES,
    RECURRENCE_UNITS,
    RECURRENCE_WEEKDAYS,
    recurrenceOfChoice,
    sameRecurrence,
    type Recurrence,
    type RecurrenceAnchor,
    type RecurrenceChoice,
    type RecurrenceMode,
    type RecurrenceUnit,
    type RecurrenceWeekday,
  } from '$lib/logic/recurrence.ts';

  import { recurrenceText, UNIT_NAMES, WEEKDAY_LONG, WEEKDAY_SHORT } from './recurrence-text.ts';

  interface Props {
    /** How the card repeats now; none for a card that does not. */
    recurrence: Recurrence | undefined;
    /** The board lets its cards repeat. */
    allowed: boolean;
    /** Card due date, used to render month-end summaries (e.g. "매월 말일"). */
    dueDate?: CalendarDate | undefined;
    onChange: (recurrence: Recurrence | undefined) => void;
  }

  let { recurrence, allowed, dueDate, onChange }: Props = $props();

  const uid = $props.id();
  const CHOICE_NAMES: Record<RecurrenceChoice, () => string> = {
    none: () => m.property_date_repeat_none(),
    daily: () => m.property_date_repeat_daily(),
    weekly: () => m.property_date_repeat_weekly(),
    biweekly: () => m.property_date_repeat_biweekly(),
    monthly: () => m.property_date_repeat_monthly(),
    yearly: () => m.property_date_repeat_yearly(),
    custom: () => m.property_date_repeat_custom(),
  };

  const MODE_NAMES: Record<RecurrenceMode, () => string> = {
    spawn_next: () => m.property_date_repeat_mode_spawn_next(),
    advance_due: () => m.property_date_repeat_mode_advance_due(),
  };

  /** "Custom" was picked for a recurrence that is one of the others: its fields stay open. */
  let ownOpen = $state(false);
  const choice = $derived<RecurrenceChoice>(
    ownOpen && recurrence ? 'custom' : choiceOf(recurrence),
  );
  const summary = $derived(recurrence ? recurrenceText(recurrence, dueDate) : '');
  const selectedDays = $derived<readonly RecurrenceWeekday[]>(recurrence?.byWeekday ?? []);

  function choose(event: Event): void {
    const picked = (event.currentTarget as HTMLSelectElement).value as RecurrenceChoice;
    ownOpen = picked === 'custom';
    const next = recurrenceOfChoice(picked, recurrence);
    if (!sameRecurrence(next, recurrence)) onChange(next);
  }

  /** Repeating otherwise, normalize and emit the updated rule. */
  function change(part: Partial<Recurrence>): void {
    if (!recurrence) return;
    const merged: Recurrence = { ...anew(recurrence), ...part };
    if (merged.unit !== 'week') delete merged.byWeekday;
    if (merged.mode === 'spawn_next') delete merged.mode;
    const normalized = anew(merged);
    if (!sameRecurrence(normalized, recurrence)) onChange(normalized);
  }

  function setEvery(event: Event): void {
    const input = event.currentTarget as HTMLInputElement;
    const typed = Math.round(Number(input.value));
    const every = Number.isFinite(typed) ? Math.min(Math.max(typed, 1), MOST_PERIODS) : 1;
    input.value = String(every);
    if (every !== recurrence?.every) change({ every });
  }

  function toggleWeekday(day: RecurrenceWeekday): void {
    if (recurrence?.unit !== 'week') return;
    const current = recurrence.byWeekday ?? [];
    const next = current.includes(day) ? current.filter((d) => d !== day) : [...current, day];
    const ordered = RECURRENCE_WEEKDAYS.filter((each) => next.includes(each));
    change({ byWeekday: ordered.length > 0 ? ordered : undefined });
  }

  function setUntil(event: Event): void {
    if (!recurrence) return;
    const raw = (event.currentTarget as HTMLInputElement).value.trim();
    if (!raw) {
      change({ until: undefined });
      return;
    }
    const parsed = parseCalendarDate(raw);
    if (parsed) change({ until: parsed });
  }

  const boxClass =
    'h-8 max-w-full min-w-0 rounded-lg border border-input-border bg-transparent text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:opacity-50 dark:bg-input/30 fine:md:text-sm group-data-[presentation=sheet]/surface:h-touch';
  const fieldClass = `${boxClass} px-1.5 group-data-[presentation=sheet]/surface:px-3`;
  /**
   * A list to pick from keeps room at its end for its arrow, in a bottom sheet
   * too: a `px-` of the sheet would undo `pr-8` there.
   */
  const selectClass = `${boxClass} pr-8 pl-2`;
</script>

<div role="group" aria-labelledby="{uid}-label" data-slot="recurrence" class="flex flex-col gap-2">
  <div
    class="flex min-h-8 items-center justify-between gap-2 px-2 group-data-[presentation=sheet]/surface:min-h-touch"
  >
    <label for="{uid}-choice" id="{uid}-label" class="text-sm">{m.property_date_repeat()}</label>
    <div class="flex min-w-0 items-center gap-1">
      <select
        id="{uid}-choice"
        class={selectClass}
        value={choice}
        disabled={!allowed && !recurrence}
        onchange={choose}
      >
        {#each RECURRENCE_CHOICES as each (each)}
          <option value={each} disabled={!allowed && each !== 'none'}>
            {CHOICE_NAMES[each]()}
          </option>
        {/each}
      </select>
      {#if recurrence}
        <button
          type="button"
          class="inline-flex size-8 items-center justify-center rounded-lg text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          aria-label={m.property_date_repeat_clear()}
          title={m.property_date_repeat_clear()}
          data-slot="recurrence-clear"
          onclick={() => {
            ownOpen = false;
            onChange(undefined);
          }}
        >
          <XIcon class="size-3.5" aria-hidden="true" />
        </button>
      {/if}
    </div>
  </div>

  {#if choice === 'custom' && recurrence && allowed}
    <div class="flex flex-wrap items-center justify-end gap-1.5 px-2" data-slot="recurrence-own">
      <input
        type="number"
        inputmode="numeric"
        min="1"
        max={MOST_PERIODS}
        class="{fieldClass} w-16"
        aria-label={m.property_date_repeat_every()}
        value={recurrence.every}
        onchange={setEvery}
      />
      <select
        class={selectClass}
        aria-label={m.property_date_repeat_unit()}
        value={recurrence.unit}
        onchange={(event) => {
          change({ unit: event.currentTarget.value as RecurrenceUnit });
        }}
      >
        {#each RECURRENCE_UNITS as unit (unit)}
          <option value={unit}>{UNIT_NAMES[unit]()}</option>
        {/each}
      </select>
      <select
        class={selectClass}
        aria-label={m.property_date_repeat_from()}
        value={recurrence.anchor}
        onchange={(event) => {
          change({ anchor: event.currentTarget.value as RecurrenceAnchor });
        }}
      >
        <option value="due">{m.property_date_repeat_from_due()}</option>
        <option value="done">{m.property_date_repeat_from_done()}</option>
      </select>
    </div>
  {/if}

  {#if recurrence && allowed}
    {#if recurrence.unit === 'week'}
      <div class="flex flex-col gap-1 px-2" data-slot="recurrence-weekdays">
        <span class="text-xs text-muted-foreground">{m.property_date_repeat_weekdays()}</span>
        <div
          class="flex flex-wrap gap-1"
          role="group"
          aria-label={m.property_date_repeat_weekdays()}
        >
          {#each RECURRENCE_WEEKDAYS as day (day)}
            {@const active = selectedDays.includes(day)}
            <button
              type="button"
              aria-pressed={active}
              aria-label={WEEKDAY_LONG[day]()}
              data-weekday={day}
              class={[
                'min-w-8 rounded-md border px-1.5 py-1 text-xs font-medium transition-colors focus-visible:ring-2 focus-visible:ring-ring',
                active
                  ? 'border-primary bg-primary text-primary-foreground'
                  : 'border-input-border bg-transparent text-foreground hover:bg-accent',
              ]}
              onclick={() => {
                toggleWeekday(day);
              }}
            >
              {WEEKDAY_SHORT[day]()}
            </button>
          {/each}
        </div>
      </div>
    {/if}

    <div class="flex flex-wrap items-center justify-between gap-2 px-2">
      <label for="{uid}-until" class="text-xs text-muted-foreground">
        {m.property_date_repeat_until()}
      </label>
      <div class="flex min-w-0 items-center gap-1">
        <input
          id="{uid}-until"
          type="date"
          class={fieldClass}
          data-slot="recurrence-until"
          value={recurrence.until ?? ''}
          onchange={setUntil}
        />
        {#if recurrence.until}
          <button
            type="button"
            class="inline-flex size-7 items-center justify-center rounded-md text-muted-foreground group-data-[presentation=sheet]/surface:size-touch hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
            aria-label={m.property_date_repeat_until_clear()}
            onclick={() => {
              change({ until: undefined });
            }}
          >
            <XIcon class="size-3.5" aria-hidden="true" />
          </button>
        {/if}
      </div>
    </div>

    <div class="flex flex-wrap items-center justify-between gap-2 px-2">
      <label for="{uid}-mode" class="text-xs text-muted-foreground">
        {m.property_date_repeat_mode()}
      </label>
      <select
        id="{uid}-mode"
        class={selectClass}
        data-slot="recurrence-mode"
        value={modeOf(recurrence)}
        onchange={(event) => {
          change({ mode: event.currentTarget.value as RecurrenceMode });
        }}
      >
        {#each RECURRENCE_MODES as mode (mode)}
          <option value={mode}>{MODE_NAMES[mode]()}</option>
        {/each}
      </select>
    </div>

    <p class="px-2 text-xs font-medium text-foreground" data-slot="recurrence-summary">
      {summary}
    </p>
  {/if}

  {#if !allowed}
    <p class="px-2 text-xs text-muted-foreground" data-slot="recurrence-needs-rules">
      {m.property_date_repeat_needs_rules()}
    </p>
  {:else if recurrence}
    <p class="px-2 text-xs text-muted-foreground">
      {modeOf(recurrence) === 'advance_due'
        ? m.property_date_repeat_hint_advance()
        : m.property_date_repeat_hint()}
    </p>
  {/if}
</div>
