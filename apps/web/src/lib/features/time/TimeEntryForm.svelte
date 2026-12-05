<!--
  Inner form for creating or editing a personal time entry.
  Mounted only while `TimeEntryDialog` is open so initial state comes directly
  from props with no syncing `$effect`. Supports natural-language duration input
  (`1h 30m`, `1시간 30분`, `90분`, `1.5`, `1분 30초`), preset/additive quick chips, and
  defaults to the viewed `defaultDate` (`anchor`, at 09:00 on its clocks) and active
  `defaultKind`. The bounds are held as instants to the millisecond, so what is saved is
  the length shown, seconds and all.
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { dateOfInstant, type CalendarDate } from '$lib/logic/dates.ts';
  import {
    formatDurationInput,
    fromDateTimeInput,
    MAX_DURATION_INPUT_HOURS,
    parseDurationInput,
    TIME_ENTRY_KINDS,
    TIME_NOTE_MAX_CHARS,
    toDateTimeInput,
    wallClockTime,
    type TimeEntryKind,
  } from '$lib/logic/time.ts';
  import {
    isBackendError,
    isPasswordSignInRequired,
    isSignedOut,
    ssoOrgOf,
  } from '$lib/state/backend.ts';
  import type { CreateTimeEntryRequest, TimeEntry, TimeEntryPatch } from '$lib/state/time-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import { KIND_BADGE_CLASS, kindLabel } from './time-labels.ts';

  interface Props {
    mode: 'create' | 'edit';
    entry?: TimeEntry | undefined;
    timeZone: string;
    defaultDate?: CalendarDate | undefined;
    defaultKind?: TimeEntryKind | undefined;
    onCreate: (request: CreateTimeEntryRequest) => Promise<void>;
    onPatch: (entryId: string, patch: TimeEntryPatch) => Promise<void>;
    onCancel: () => void;
    onSaved: () => void;
  }

  let {
    mode,
    entry,
    timeZone,
    defaultDate,
    defaultKind,
    onCreate,
    onPatch,
    onCancel,
    onSaved,
  }: Props = $props();

  const MINUTE_MS = 60_000;

  const uid = $props.id();
  /** Now, to the minute: an untouched new entry saves the minutes its fields show. */
  const initialNow = Math.floor(Date.now() / MINUTE_MS) * MINUTE_MS;
  const initialZone = untrack(() => timeZone);
  const initialDefaultDate = untrack(() => defaultDate);
  const todayInZone = dateOfInstant(initialNow, initialZone);
  const initialMode = untrack(() => mode);
  const anchorOnOtherDate = $derived(
    mode === 'create' && initialDefaultDate !== undefined && initialDefaultDate !== todayInZone,
  );
  const initialOnOtherDate = Boolean(
    initialMode === 'create' && initialDefaultDate && initialDefaultDate !== todayInZone,
  );

  const initialStart = untrack(() => {
    if (entry) return entry.startedAt;
    if (initialOnOtherDate && initialDefaultDate) {
      // 09:00 on the clocks of that day, which may be 23 or 25 hours long.
      return wallClockTime(initialDefaultDate, 9, 0, initialZone);
    }
    return initialNow - 30 * MINUTE_MS;
  });
  const initialEnd = untrack(() => {
    if (entry) return entry.endedAt;
    if (initialOnOtherDate) return initialStart + 30 * MINUTE_MS;
    return initialNow;
  });

  /**
   * The bounds as instants, to the millisecond: an entry kept by the timer has its seconds,
   * and a typed `30s` or a chip on it must save the length it shows. The two fields show them
   * to the minute and replace a bound only when the reader edits that field. Unset (`undefined`)
   * while its field is empty or not a time; the end of a running entry starts so.
   */
  let startMs = $state<number | undefined>(initialStart);
  let endMs = $state<number | undefined>(initialEnd ?? undefined);
  /** What the reader typed in a field that is not a time: shown as typed, refused on save. */
  let startUnread = $state<string | undefined>();
  let endUnread = $state<string | undefined>();
  const startedInput = $derived(
    startUnread ?? (startMs === undefined ? '' : toDateTimeInput(startMs, timeZone)),
  );
  const endedInput = $derived(
    endUnread ?? (endMs === undefined ? '' : toDateTimeInput(endMs, timeZone)),
  );

  let kind = $state<TimeEntryKind>(untrack(() => entry?.kind ?? defaultKind ?? 'study'));
  let durationText = $state('');
  /** The duration was typed, not set by a chip: only typing is held to the parser's cap. */
  let durationTyped = $state(false);
  let startEdited = $state(false);
  let note = $state(untrack(() => entry?.note ?? ''));
  let saving = $state(false);
  let errorText = $state('');

  const isRunningEdit = $derived(mode === 'edit' && entry?.endedAt === null);
  const noteLength = $derived(Array.from(note).length);

  const PRESET_CHIPS: readonly { id: string; ms: number; label: () => string }[] = [
    { id: '15m', ms: 15 * MINUTE_MS, label: () => m.time_chip_15m() },
    { id: '30m', ms: 30 * MINUTE_MS, label: () => m.time_chip_30m() },
    { id: '60m', ms: 60 * MINUTE_MS, label: () => m.time_chip_1h() },
  ];

  const ADD_CHIPS: readonly { id: string; deltaMs: number; label: () => string }[] = [
    { id: 'plus-15m', deltaMs: 15 * MINUTE_MS, label: () => m.time_chip_plus_15m() },
    { id: 'plus-30m', deltaMs: 30 * MINUTE_MS, label: () => m.time_chip_plus_30m() },
  ];

  function currentSpanMs(): number {
    return Math.max(0, (endMs ?? initialNow) - (startMs ?? initialStart));
  }

  /** Gives the entry the length `ms`: back from its end for a new entry of today, else on from its start. */
  function applyDurationMs(ms: number): void {
    errorText = '';
    startUnread = undefined;
    endUnread = undefined;
    if (mode === 'create' && !anchorOnOtherDate && !startEdited) {
      const end = endMs ?? initialNow;
      endMs = end;
      startMs = end - ms;
    } else {
      const start = startMs ?? initialStart;
      startMs = start;
      endMs = start + ms;
    }
  }

  function selectPreset(ms: number): void {
    applyDurationMs(ms);
    durationText = formatDurationInput(ms);
    durationTyped = false;
  }

  /** Adds to the length, past a day too: an end typed in its field may be as late. */
  function addDuration(deltaMs: number): void {
    const nextMs = currentSpanMs() + deltaMs;
    applyDurationMs(nextMs);
    durationText = formatDurationInput(nextMs);
    durationTyped = false;
  }

  function onDurationInput(): void {
    errorText = '';
    durationTyped = true;
    const trimmed = durationText.trim();
    if (trimmed === '') return;
    const parsed = parseDurationInput(trimmed);
    if (parsed !== undefined) applyDurationMs(parsed);
  }

  /** The reader edited the start field: its minute is the start now. */
  function editStart(value: string): void {
    startMs = fromDateTimeInput(value, timeZone);
    startUnread = startMs === undefined ? value : undefined;
    startEdited = true;
    durationText = '';
    durationTyped = false;
    errorText = '';
  }

  /**
   * The reader edited the end field: its minute is the end now, or none while it is empty.
   * One that is not a time is kept apart from an empty one: it is refused, not saved as running.
   */
  function editEnd(value: string): void {
    const empty = value.trim() === '';
    endMs = empty ? undefined : fromDateTimeInput(value, timeZone);
    endUnread = !empty && endMs === undefined ? value : undefined;
    durationText = '';
    durationTyped = false;
    errorText = '';
  }

  function validate(): { startedAt: number; endedAt: number | null } | undefined {
    if (
      durationTyped &&
      durationText.trim() !== '' &&
      parseDurationInput(durationText) === undefined
    ) {
      errorText = m.time_error_invalid_duration({ max: MAX_DURATION_INPUT_HOURS });
      return undefined;
    }
    const startedAt = startMs;
    if (startedAt === undefined) {
      errorText = m.time_error_invalid_start();
      return undefined;
    }
    if (endUnread !== undefined) {
      errorText = m.time_error_invalid_end();
      return undefined;
    }
    // No end: a running entry stays running; any other must have one.
    const endedAt = endMs ?? null;
    if (endedAt === null && !isRunningEdit) {
      errorText = mode === 'edit' ? m.time_error_reopen_forbidden() : m.time_error_invalid_end();
      return undefined;
    }
    if (endedAt !== null && endedAt < startedAt) {
      errorText = m.time_error_end_before_start();
      return undefined;
    }
    if (noteLength > TIME_NOTE_MAX_CHARS) {
      errorText = m.time_error_note_too_long({ limit: TIME_NOTE_MAX_CHARS });
      return undefined;
    }
    return { startedAt, endedAt };
  }

  function serverErrorMessage(error: unknown): string {
    if (isBackendError(error) && error.status === 400) {
      if (error.refusalAt('/endedAt') || error.refusalAt('/startedAt')) {
        return m.time_error_end_before_start();
      }
      if (error.refusalAt('/note')?.reason === 'too_long') {
        return m.time_error_note_too_long({ limit: TIME_NOTE_MAX_CHARS });
      }
    }
    return m.app_problem_save();
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (saving) return;
    errorText = '';
    const valid = validate();
    if (!valid) return;

    saving = true;
    try {
      if (mode === 'create') {
        if (valid.endedAt === null) {
          errorText = m.time_error_invalid_end();
          return;
        }
        await onCreate({
          kind,
          startedAt: valid.startedAt,
          endedAt: valid.endedAt,
          ...(note !== '' ? { note } : {}),
        });
      } else if (entry) {
        const patch: TimeEntryPatch = {};
        if (kind !== entry.kind) patch.kind = kind;
        if (valid.startedAt !== entry.startedAt) patch.startedAt = valid.startedAt;
        if (valid.endedAt !== null && valid.endedAt !== entry.endedAt) {
          patch.endedAt = valid.endedAt;
        }
        if (note !== entry.note) patch.note = note;
        if (Object.keys(patch).length > 0) await onPatch(entry.id, patch);
      }
      onSaved();
    } catch (error) {
      if (isPasswordSignInRequired(error) || ssoOrgOf(error) !== undefined || isSignedOut(error)) {
        onCancel();
        return;
      }
      errorText = serverErrorMessage(error);
    } finally {
      saving = false;
    }
  }
</script>

<form class="flex flex-col gap-4" onsubmit={(event) => void submit(event)} novalidate>
  <fieldset class="flex min-w-0 flex-col gap-2">
    <legend class="text-sm font-medium">{m.time_field_kind()}</legend>
    <div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
      {#each TIME_ENTRY_KINDS as candidate (candidate)}
        <button
          type="button"
          data-testid="time-form-kind-{candidate}"
          aria-pressed={kind === candidate}
          class={[
            'flex min-h-9 items-center justify-center rounded-md border px-2.5 text-sm font-medium transition-colors roomy:min-h-touch',
            kind === candidate
              ? [KIND_BADGE_CLASS[candidate], 'ring-2 ring-ring/50']
              : 'border-border bg-background text-muted-foreground hover:bg-muted',
          ]}
          onclick={() => {
            kind = candidate;
          }}
        >
          {kindLabel(candidate)}
        </button>
      {/each}
    </div>
  </fieldset>

  {#if !isRunningEdit}
    <div class="flex flex-col gap-2">
      <Label for="{uid}-duration">{m.time_field_duration()}</Label>
      <Input
        id="{uid}-duration"
        type="text"
        autocomplete="off"
        bind:value={durationText}
        placeholder={m.time_field_duration_placeholder()}
        data-testid="time-form-duration"
        class="text-base fine:md:text-sm roomy:min-h-touch"
        oninput={onDurationInput}
      />
      <div
        class="flex flex-wrap items-center gap-1.5"
        role="group"
        aria-label={m.time_quick_chips_label()}
        data-testid="time-quick-chips"
      >
        {#each PRESET_CHIPS as chip (chip.id)}
          <button
            type="button"
            data-testid="time-chip-{chip.id}"
            class="inline-flex min-h-8 items-center rounded-md border border-border bg-background px-2.5 text-xs font-medium text-foreground transition-colors hover:bg-muted roomy:min-h-touch"
            onclick={() => {
              selectPreset(chip.ms);
            }}
          >
            {chip.label()}
          </button>
        {/each}
        {#each ADD_CHIPS as chip (chip.id)}
          <button
            type="button"
            data-testid="time-chip-{chip.id}"
            class="inline-flex min-h-8 items-center rounded-md border border-dashed border-input-border bg-muted/40 px-2.5 text-xs font-medium text-foreground transition-colors hover:bg-muted roomy:min-h-touch"
            onclick={() => {
              addDuration(chip.deltaMs);
            }}
          >
            {chip.label()}
          </button>
        {/each}
      </div>
    </div>
  {/if}

  <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
    <div class="flex min-w-0 flex-col gap-1.5">
      <Label for="{uid}-start">{m.time_field_started_at()}</Label>
      <Input
        id="{uid}-start"
        type="datetime-local"
        bind:value={() => startedInput, editStart}
        required
        data-testid="time-form-started-at"
        class="text-base fine:md:text-sm roomy:min-h-touch"
      />
    </div>
    <div class="flex min-w-0 flex-col gap-1.5">
      <Label for="{uid}-end">{m.time_field_ended_at()}</Label>
      <Input
        id="{uid}-end"
        type="datetime-local"
        bind:value={() => endedInput, editEnd}
        required={!isRunningEdit}
        data-testid="time-form-ended-at"
        class="text-base fine:md:text-sm roomy:min-h-touch"
      />
    </div>
  </div>

  {#if isRunningEdit}
    <p class="text-xs text-muted-foreground">{m.time_field_ended_at_running_hint()}</p>
  {/if}

  <div class="flex flex-col gap-1.5">
    <div class="flex items-center justify-between gap-2">
      <Label for="{uid}-note">{m.time_field_note()}</Label>
      <span
        class={[
          'text-xs tabular-nums',
          noteLength > TIME_NOTE_MAX_CHARS ? 'text-destructive' : 'text-muted-foreground',
        ]}
      >
        {noteLength}/{TIME_NOTE_MAX_CHARS}
      </span>
    </div>
    <Textarea
      id="{uid}-note"
      bind:value={note}
      rows={3}
      placeholder={m.time_field_note_placeholder()}
      data-testid="time-form-note"
      class="resize-none text-base fine:md:text-sm"
    />
  </div>

  <p role="alert" data-testid="time-form-error" class="text-sm text-destructive empty:hidden">
    {errorText}
  </p>

  <div class="flex flex-wrap justify-end gap-2 pt-1">
    <Button
      type="button"
      variant="outline"
      class="roomy:min-h-touch"
      disabled={saving}
      onclick={onCancel}
    >
      {m.shared_cancel()}
    </Button>
    <Button
      type="submit"
      data-testid="time-form-submit"
      class="roomy:min-h-touch"
      disabled={saving}
    >
      {m.time_save()}
    </Button>
  </div>
</form>
