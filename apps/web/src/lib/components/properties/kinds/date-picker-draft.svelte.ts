/**
 * Working copy and editing actions for `DateProperty.svelte`: manages the
 * open draft, range/time toggles, typed date inputs, calendar picks, and
 * commit-on-close semantics.
 */
import { parseDate, type DateValue as PickedDay } from '@internationalized/date';
import type { DateRange as PickedRange } from 'bits-ui';

import { isComposing } from '$lib/keys.ts';
import {
  DEFAULT_HOUR,
  hasTime,
  instantOfWallTime,
  orderRange,
  parseTypedDate,
  typedDateText,
  withDay,
  withTime,
  withTimeOfDay,
  withoutTime,
} from '$lib/logic/date-entry.ts';
import {
  dateOfInstant,
  dateOfPoint,
  type CalendarDate,
  type DatePoint,
  type DateValue,
} from '$lib/logic/dates.ts';
import { formatDateValue, type StoredDateValue } from '$lib/logic/wire.ts';

export interface DatePickerDraftSource {
  stored: () => DateValue;
  zone: () => string;
  locale: () => string;
  now: () => number | undefined;
  mixed: () => boolean;
  onChange: () => ((value: StoredDateValue | undefined) => void) | undefined;
}

export class DatePickerDraft {
  readonly #source: DatePickerDraftSource;

  open = $state(false);
  /** The copy the picker works on. */
  draft = $state.raw<DateValue>({});
  // Whether the value is a range, and whether it carries a time, are choices
  // of their own: a range can be on before its end is picked, and the time
  // before there is a day.
  rangeOn = $state(false);
  timeOn = $state(false);
  today = $state<CalendarDate | undefined>(undefined);
  /** The month the calendar shows. */
  month = $state<PickedDay | undefined>(undefined);

  readonly fromDay = $derived.by(() =>
    this.draft.from ? dateOfPoint(this.draft.from, this.#source.zone()) : undefined,
  );
  readonly toDay = $derived.by(() =>
    this.draft.to ? dateOfPoint(this.draft.to, this.#source.zone()) : undefined,
  );
  readonly pickedDay = $derived(this.fromDay ? parseDate(this.fromDay) : undefined);
  readonly pickedRange = $derived({
    start: this.fromDay ? parseDate(this.fromDay) : undefined,
    end: this.toDay ? parseDate(this.toDay) : undefined,
  });

  // The typed dates follow the value; while a person types, the text is theirs.
  fromText = $derived.by(() =>
    this.fromDay ? typedDateText(this.fromDay, this.#source.locale()) : '',
  );
  toText = $derived.by(() => (this.toDay ? typedDateText(this.toDay, this.#source.locale()) : ''));

  /**
   * `open`, for the moment the component is removed. Not reactive on purpose:
   * while a component is being removed its state reads as it was before the
   * change that removes it, and closing the picker can be that change.
   */
  #picking = false;
  /** "Clear" was pressed over values that differ (`mixed`). */
  #clearedAll = false;

  constructor(source: DatePickerDraftSource, startOpen: boolean) {
    this.#source = source;
    if (startOpen) {
      this.begin();
      this.open = true;
      this.#picking = true;
    }
  }

  destroyIfPicking(): void {
    if (this.#picking) this.commit();
  }

  begin(): void {
    const stored = this.#source.stored();
    const zone = this.#source.zone();
    this.#clearedAll = false;
    this.draft = stored;
    this.rangeOn = stored.to !== undefined;
    this.timeOn = hasTime(stored);
    const today = dateOfInstant(this.#source.now() ?? Date.now(), zone);
    this.today = today;
    this.month = parseDate(stored.from ? dateOfPoint(stored.from, zone) : today);
  }

  commit(): void {
    const next = formatDateValue(this.draft);
    const before = formatDateValue(this.#source.stored());
    // Cleared over values that differ: nothing shown changed, but every card's value goes.
    const cleared = this.#source.mixed() && this.#clearedAll && next === undefined;
    if (cleared || next?.from !== before?.from || next?.to !== before?.to) {
      this.#source.onChange()?.(next);
    }
  }

  readonly setOpen = (next: boolean): void => {
    if (next === this.open) return;
    if (next) {
      this.begin();
    } else {
      // A date still being typed counts: closing settles it as leaving the field does.
      this.typeFrom();
      if (this.rangeOn) this.typeTo();
      this.commit();
    }
    this.open = next;
    this.#picking = next;
  };

  /** A new end of the value on a day: nine in the morning when the value carries a time. */
  #pointOn(day: CalendarDate): DatePoint {
    const zone = this.#source.zone();
    return this.timeOn
      ? { instant: instantOfWallTime({ date: day, hour: DEFAULT_HOUR, minute: 0 }, zone) }
      : { date: day };
  }

  #startOn(day: CalendarDate): DatePoint {
    return this.draft.from
      ? withDay(this.draft.from, day, this.#source.zone())
      : this.#pointOn(day);
  }

  pickDay(day: CalendarDate): void {
    this.draft = { from: this.#startOn(day) };
  }

  readonly setPickedDay = (picked: PickedDay | undefined): void => {
    if (picked) this.pickDay(picked.toString() as CalendarDate);
  };

  pickRange(start: CalendarDate, end: CalendarDate | undefined): void {
    const from = this.#startOn(start);
    if (end === undefined) {
      // A new range has begun; its end is the next day picked.
      this.draft = { from };
      return;
    }
    // The end takes the time of day the old end had, or the start's.
    this.draft = orderRange(
      { from, to: withDay(this.draft.to ?? from, end, this.#source.zone()) },
      'from',
    );
  }

  readonly setPickedRange = (range: PickedRange | undefined): void => {
    if (range?.start) {
      this.pickRange(
        range.start.toString() as CalendarDate,
        range.end?.toString() as CalendarDate | undefined,
      );
    }
  };

  readonly pickToday = (): void => {
    const today = this.today;
    if (today === undefined) return;
    if (this.rangeOn && this.fromDay !== undefined && this.toDay === undefined) {
      this.pickRange(
        this.fromDay <= today ? this.fromDay : today,
        this.fromDay <= today ? today : this.fromDay,
      );
    } else {
      this.pickDay(today);
    }
    this.month = parseDate(today);
  };

  readonly typeFrom = (): void => {
    const locale = this.#source.locale();
    const day = parseTypedDate(this.fromText, locale);
    if (day !== undefined && day !== this.fromDay) {
      this.draft = orderRange({ ...this.draft, from: this.#startOn(day) }, 'from');
      this.month = parseDate(day);
    }
    // What was typed becomes the date as the language writes it, or goes back to what it was.
    const settled = day ?? this.fromDay;
    this.fromText = settled ? typedDateText(settled, locale) : '';
  };

  readonly typeTo = (): void => {
    const locale = this.#source.locale();
    const zone = this.#source.zone();
    const day = parseTypedDate(this.toText, locale);
    if (day !== undefined && day !== this.toDay) {
      this.draft = this.draft.from
        ? orderRange(
            { from: this.draft.from, to: withDay(this.draft.to ?? this.draft.from, day, zone) },
            'to',
          )
        : { from: this.#pointOn(day) };
      this.month = parseDate(day);
    }
    const settled = day ?? this.toDay;
    this.toText = settled ? typedDateText(settled, locale) : '';
  };

  canonical(day: CalendarDate | undefined): string {
    return day ? typedDateText(day, this.#source.locale()) : '';
  }

  /** Enter settles a typed date; Escape puts back the date it was, when it was changed. */
  typedKeys(event: KeyboardEvent, settle: () => void, changed: boolean): void {
    if (isComposing(event)) return;
    if (event.key === 'Enter') {
      event.preventDefault();
      settle();
    } else if (event.key === 'Escape' && changed) {
      // The first Escape puts the date back; the next one closes the picker.
      event.preventDefault();
      event.stopPropagation();
      this.fromText = this.canonical(this.fromDay);
      this.toText = this.canonical(this.toDay);
    }
  }

  setTime(end: 'from' | 'to', hour: number, minute: number): void {
    const point = this.draft[end];
    if (point?.instant === undefined) return;
    const moved = { instant: withTimeOfDay(point.instant, hour, minute, this.#source.zone()) };
    this.draft = orderRange(
      end === 'from' ? { ...this.draft, from: moved } : { ...this.draft, to: moved },
      end,
    );
  }

  readonly toggleRange = (on: boolean): void => {
    this.rangeOn = on;
    if (!on && this.draft.from) this.draft = { from: this.draft.from };
  };

  readonly toggleTime = (on: boolean): void => {
    const zone = this.#source.zone();
    this.timeOn = on;
    this.draft = on ? withTime(this.draft, zone) : withoutTime(this.draft, zone);
  };

  readonly clear = (): void => {
    this.#clearedAll = this.#source.mixed();
    this.draft = {};
    this.rangeOn = false;
    this.timeOn = false;
  };
}
