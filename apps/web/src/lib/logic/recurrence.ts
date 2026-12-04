/**
 * Cards that repeat (a card's `recurrence`): every `every` days, weeks,
 * months or years, counted from the due date (`due`) or from the day the
 * card is done (`done`), with optional `byWeekday` (for weekly rules),
 * inclusive `until` date, and completion `mode` (`spawn_next` default or
 * `advance_due`). Only a board with a rule of done and a date property lets
 * a card repeat.
 *
 * The dates mirror the server's (`crates/model/src/recurrence.rs`): see
 * `recurrence-dates.ts`.
 */
import { parseCalendarDate, type CalendarDate } from './dates.ts';
import type { PropertyValue } from './wire-blocks.ts';
import type { Container, DoneRule, PropertyTemplate } from './wire.ts';

export type RecurrenceUnit = 'day' | 'week' | 'month' | 'year';
export type RecurrenceAnchor = 'due' | 'done';
export type RecurrenceWeekday = 'mon' | 'tue' | 'wed' | 'thu' | 'fri' | 'sat' | 'sun';
export type RecurrenceMode = 'spawn_next' | 'advance_due';

export interface Recurrence {
  /** How many units apart: from 1 to `MOST_PERIODS`. */
  every: number;
  unit: RecurrenceUnit;
  anchor: RecurrenceAnchor;
  /**
   * The due date of the first card of the chain, which the steps are counted
   * from: the server's, handed to each next card and taken away when how the
   * card repeats or its due date is changed. None for the first card.
   */
  from?: CalendarDate;
  /** Optional weekdays (`mon`..`sun`) for weekly rules (`unit === 'week'` only). */
  byWeekday?: RecurrenceWeekday[];
  /** Optional inclusive end date (`YYYY-MM-DD`) after which the series stops. */
  until?: CalendarDate;
  /** What completing a card does (`spawn_next` default, or `advance_due`). */
  mode?: RecurrenceMode;
}

/** The most units one step may span. */
export const MOST_PERIODS = 365;

export const RECURRENCE_UNITS: readonly RecurrenceUnit[] = ['day', 'week', 'month', 'year'];

export const RECURRENCE_WEEKDAYS: readonly RecurrenceWeekday[] = [
  'mon',
  'tue',
  'wed',
  'thu',
  'fri',
  'sat',
  'sun',
];

export const RECURRENCE_MODES: readonly RecurrenceMode[] = ['spawn_next', 'advance_due'];

export function weekdayRank(day: RecurrenceWeekday): number {
  return RECURRENCE_WEEKDAYS.indexOf(day);
}

export function normalizeWeekdays(
  unit: RecurrenceUnit,
  days: readonly RecurrenceWeekday[] | undefined,
): RecurrenceWeekday[] | undefined {
  if (unit !== 'week' || !days || days.length === 0) return undefined;
  const unique = [...new Set(days)].sort((a, b) => weekdayRank(a) - weekdayRank(b));
  return unique.length > 0 ? unique : undefined;
}

/** Effective completion mode of a recurrence rule (`spawn_next` when omitted). */
export function modeOf(recurrence: Recurrence): RecurrenceMode {
  return recurrence.mode ?? 'spawn_next';
}

/** A recurrence as a card's fields hold it; undefined for anything else. */
export function readRecurrence(value: unknown): Recurrence | undefined {
  if (typeof value !== 'object' || value === null) return undefined;
  const { every, unit, anchor, from, byWeekday, until, mode } = value as Record<string, unknown>;
  if (typeof every !== 'number' || !Number.isInteger(every)) return undefined;
  if (every < 1 || every > MOST_PERIODS) return undefined;
  if (!RECURRENCE_UNITS.includes(unit as RecurrenceUnit)) return undefined;
  if (anchor !== 'due' && anchor !== 'done') return undefined;
  const parsedUnit = unit as RecurrenceUnit;
  const first = typeof from === 'string' ? parseCalendarDate(from) : undefined;
  if (from !== undefined && !first) return undefined;
  const parsedUntil = typeof until === 'string' ? parseCalendarDate(until) : undefined;
  if (until !== undefined && !parsedUntil) return undefined;
  if (first && parsedUntil && parsedUntil < first) return undefined;
  const parsedWeekdays = parseWeekdays(parsedUnit, byWeekday);
  if (parsedWeekdays === null) return undefined;
  if (mode !== undefined && mode !== 'spawn_next' && mode !== 'advance_due') return undefined;
  return {
    every,
    unit: parsedUnit,
    anchor,
    ...(first ? { from: first } : {}),
    ...(parsedWeekdays ? { byWeekday: parsedWeekdays } : {}),
    ...(parsedUntil ? { until: parsedUntil } : {}),
    ...(mode === 'advance_due' ? { mode } : {}),
  };
}

function parseWeekdays(unit: RecurrenceUnit, raw: unknown): RecurrenceWeekday[] | undefined | null {
  if (raw === undefined) return undefined;
  if (!Array.isArray(raw)) return null;
  if (raw.length === 0) return undefined;
  if (unit !== 'week') return null;
  const seen = new Set<RecurrenceWeekday>();
  for (const item of raw) {
    if (typeof item !== 'string' || !RECURRENCE_WEEKDAYS.includes(item as RecurrenceWeekday)) {
      return null;
    }
    const day = item as RecurrenceWeekday;
    if (seen.has(day)) return null;
    seen.add(day);
  }
  return [...seen].sort((a, b) => weekdayRank(a) - weekdayRank(b));
}

/** The same rule, as the first card of a chain has it (without `from`, normalized). */
export function anew(recurrence: Recurrence): Recurrence {
  const byWeekday = normalizeWeekdays(recurrence.unit, recurrence.byWeekday);
  return {
    every: recurrence.every,
    unit: recurrence.unit,
    anchor: recurrence.anchor,
    ...(byWeekday ? { byWeekday } : {}),
    ...(recurrence.until ? { until: recurrence.until } : {}),
    ...(recurrence.mode === 'advance_due' ? { mode: recurrence.mode } : {}),
  };
}

function sameWeekdays(
  a: readonly RecurrenceWeekday[] | undefined,
  b: readonly RecurrenceWeekday[] | undefined,
): boolean {
  const left = a ?? [];
  const right = b ?? [];
  return left.length === right.length && left.every((day, idx) => day === right[idx]);
}

/** Whether both rules have the same cadence (ignoring `from`, `until`, and `mode`). */
export function sameRhythm(first?: Recurrence, second?: Recurrence): boolean {
  if (!first || !second) return first === second;
  return (
    first.every === second.every &&
    first.unit === second.unit &&
    first.anchor === second.anchor &&
    sameWeekdays(
      normalizeWeekdays(first.unit, first.byWeekday),
      normalizeWeekdays(second.unit, second.byWeekday),
    )
  );
}

/** Whether both repeat alike, wherever their chains are counted from. */
export function sameRecurrence(first?: Recurrence, second?: Recurrence): boolean {
  if (!first || !second) return first === second;
  return (
    sameRhythm(first, second) && first.until === second.until && modeOf(first) === modeOf(second)
  );
}

/** What the due date editor offers: none, presets, or a custom interval/anchor. */
export type RecurrenceChoice =
  'none' | 'daily' | 'weekly' | 'biweekly' | 'monthly' | 'yearly' | 'custom';

export const RECURRENCE_CHOICES: readonly RecurrenceChoice[] = [
  'none',
  'daily',
  'weekly',
  'biweekly',
  'monthly',
  'yearly',
  'custom',
];

const PRESETS: Record<Exclude<RecurrenceChoice, 'none' | 'biweekly' | 'custom'>, RecurrenceUnit> = {
  daily: 'day',
  weekly: 'week',
  monthly: 'month',
  yearly: 'year',
};

/** The choice a recurrence is: a standard due-anchored preset, or custom. */
export function choiceOf(recurrence: Recurrence | undefined): RecurrenceChoice {
  if (!recurrence) return 'none';
  if (recurrence.anchor !== 'due') return 'custom';
  if (recurrence.unit === 'week' && recurrence.every === 2) return 'biweekly';
  if (recurrence.every !== 1) return 'custom';
  const preset = Object.entries(PRESETS).find(([, unit]) => unit === recurrence.unit);
  return (preset?.[0] as RecurrenceChoice | undefined) ?? 'custom';
}

/** The recurrence a choice makes; `custom` keeps the current one or starts every 2 weeks. */
export function recurrenceOfChoice(
  choice: RecurrenceChoice,
  current?: Recurrence,
): Recurrence | undefined {
  if (choice === 'none') return undefined;
  if (choice === 'custom') return current ?? { every: 2, unit: 'week', anchor: 'due' };
  const shared = {
    ...(current?.until ? { until: current.until } : {}),
    ...(current?.mode === 'advance_due' ? { mode: current.mode } : {}),
  };
  if (choice === 'biweekly') {
    const byWeekday = normalizeWeekdays('week', current?.byWeekday);
    return {
      every: 2,
      unit: 'week',
      anchor: 'due',
      ...(byWeekday ? { byWeekday } : {}),
      ...shared,
    };
  }
  const unit = PRESETS[choice];
  const byWeekday = unit === 'week' ? normalizeWeekdays('week', current?.byWeekday) : undefined;
  return { every: 1, unit, anchor: 'due', ...(byWeekday ? { byWeekday } : {}), ...shared };
}

/** The date property a board's cards are due by: the one it names, or its first. */
export function duePropertyOf(board: Container): PropertyTemplate | undefined {
  const dates = board.cardProperties.filter((prop) => prop.type === 'date' && prop.id !== '');
  return dates.find((prop) => prop.id === board.dueDatePropertyId) ?? dates[0];
}

/**
 * Whether a card of `board` may repeat: it has a rule of done of a property
 * it has, and names one of its date properties as its due date (the first
 * one it falls back to without a name is not enough).
 */
export function boardLetsCardsRepeat(board: Container): boolean {
  const rule = board.doneWhen;
  return (
    board.cardProperties.some(
      (prop) => prop.type === 'date' && prop.id !== '' && prop.id === board.dueDatePropertyId,
    ) &&
    rule !== null &&
    rule !== undefined &&
    board.cardProperties.some((prop) => prop.id === rule.propertyId)
  );
}

/** Whether `value` of the rule's property makes a card done. */
export function isDoneValue(rule: DoneRule, value: PropertyValue | undefined): boolean {
  if (rule.kind === 'checkbox') return value === 'true';
  const ids = Array.isArray(value) ? value : typeof value === 'string' ? [value] : [];
  return ids.some((id) => typeof id === 'string' && rule.optionIds.includes(id));
}

/**
 * The value of the rule's property the next card starts with, not done, from
 * the completed card's (`current`) and the one it had before it was done
 * (`before`): of a choice of one, the option it was in if that is one and not
 * done, else the first that is not done; of several, those chosen but the
 * done ones; of a checkbox, none.
 */
export function notDoneValue(
  property: PropertyTemplate,
  rule: DoneRule,
  current: PropertyValue | undefined,
  before?: PropertyValue,
): PropertyValue | undefined {
  const done = (id: string): boolean => rule.kind === 'option' && rule.optionIds.includes(id);
  if (property.type === 'select') {
    const was = property.options.find((opt) => opt.id === before && !done(opt.id));
    return (was ?? property.options.find((opt) => !done(opt.id)))?.id;
  }
  if (property.type === 'multiSelect') {
    const kept = (Array.isArray(current) ? current : []).filter(
      (id): id is string => typeof id === 'string' && !done(id),
    );
    return kept.length > 0 ? kept : undefined;
  }
  if (property.type === 'checkbox') return undefined;
  return current;
}
