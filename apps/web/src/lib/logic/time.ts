/**
 * Pure time-tracking calculations: period boundaries (inclusive `[from, to]`),
 * duration formatting, date-time input conversion, and live running-timer
 * summary totals.
 *
 * Every calendar and clock calculation takes an explicit IANA `timeZone`
 * argument — never reading the device clock's time zone (`fvoci/no-device-time`).
 */
import { CalendarDateTime, toZoned } from '@internationalized/date';

import {
  addDays,
  calendarDate,
  dateOfInstant,
  endOfDay,
  startOfDay,
  type CalendarDate,
} from './dates.ts';
import type { HourCycle } from './format.ts';
import type { Weekday } from './regional.ts';

/** Allowed activity categories for a time entry, in display order. */
export const TIME_ENTRY_KINDS = ['lecture', 'study', 'work', 'other'] as const;

export type TimeEntryKind = (typeof TIME_ENTRY_KINDS)[number];

/** Maximum Unicode scalar length of a time entry note (matches server). */
export const TIME_NOTE_MAX_CHARS = 1000;

/** Maximum valid epoch millisecond timestamp accepted by the server. */
export const TIME_MAX_TIMESTAMP = 8_640_000_000_000_000;

/**
 * The longest duration the typed field takes: a day. A bare number is hours (`"1.5"`), so a
 * slip such as `"45"` or `"90"` meant as minutes, or `"10000h"`, would otherwise make an entry
 * of days; a longer one is made with its start and end instead.
 */
export const MAX_DURATION_INPUT_HOURS = 24;
const MAX_PARSED_DURATION_MS = MAX_DURATION_INPUT_HOURS * 3_600_000;
const HOUR_MS = 3_600_000;
const MINUTE_MS = 60_000;
const SECOND_MS = 1_000;

/** Period granularity for the personal "My time" summary screen. */
export type TimePeriod = 'day' | 'week' | 'month';

export interface TimePeriodBounds {
  /** Inclusive start timestamp (epoch ms). */
  from: number;
  /** Inclusive end timestamp (epoch ms): `startOfNextPeriod - 1`. */
  to: number;
  firstDay: CalendarDate;
  lastDay: CalendarDate;
}

export interface DurationParts {
  hours: number;
  minutes: number;
  seconds: number;
}

export interface KindTotals {
  lecture: number;
  study: number;
  work: number;
  other: number;
}

export interface SummaryLike {
  totalMs: number;
  byKind: KindTotals;
  count: number;
}

export interface RunningLike {
  kind: TimeEntryKind;
  startedAt: number;
  endedAt: number | null;
}

const pad2 = (value: number): string => String(value).padStart(2, '0');

/** Splits a non-negative millisecond duration into whole hours, minutes, and seconds. */
export function durationParts(ms: number): DurationParts {
  const totalSeconds = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  return { hours, minutes, seconds };
}

/** Formats elapsed milliseconds as `HH:MM:SS` (clamped at 00:00:00). */
export function formatTimerClock(ms: number): string {
  const { hours, minutes, seconds } = durationParts(ms);
  return `${pad2(hours)}:${pad2(minutes)}:${pad2(seconds)}`;
}

/**
 * Formats a positive millisecond duration as compact `"1h 30m"` / `"45m"` / `"1h 4m 25s"` text,
 * seconds included whenever there are any: what it shows is what `parseDurationInput` reads back.
 */
export function formatDurationInput(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return '';
  const { hours, minutes, seconds } = durationParts(Math.round(ms));
  const parts: string[] = [];
  if (hours > 0) parts.push(`${hours}h`);
  if (minutes > 0) parts.push(`${minutes}m`);
  if (seconds > 0) parts.push(`${seconds}s`);
  return parts.join(' ') || '1s';
}

const COLON_DURATION = /^(\d+):([0-5]\d)(?::([0-5]\d))?$/;
const BARE_HOURS = /^(?:\d+(?:\.\d+)?|\.\d+)$/;
const HALF_HOUR_KO = /^반\s*시간$/;
const DURATION_TOKEN =
  /(\d+(?:\.\d+)?|\.\d+)\s*(hours?|hrs?|hr|h|시간|minutes?|mins?|min|m|분|seconds?|secs?|sec|s|초)|(반)|(\d+)/giy;

function validParsedMs(ms: number): number | undefined {
  const rounded = Math.round(ms);
  return Number.isFinite(rounded) && rounded > 0 && rounded <= MAX_PARSED_DURATION_MS
    ? rounded
    : undefined;
}

/**
 * Parses natural-language duration input into milliseconds.
 *
 * Accepts English and Korean unit expressions (`"1h 30m"`, `"1시간 30분"`,
 * `"1시간 반"`, `"90분"`, `"45m"`, `"1분 30초"`), colon form (`"1:30"`), and bare decimal or
 * integer hours (`"1.5"` -> 1h 30m). Returns `undefined` when invalid, `<= 0`, or longer
 * than `MAX_DURATION_INPUT_HOURS`.
 */
export function parseDurationInput(raw: string): number | undefined {
  const text = raw.trim();
  if (text === '') return undefined;
  if (HALF_HOUR_KO.test(text)) return 30 * MINUTE_MS;
  const colon = COLON_DURATION.exec(text);
  if (colon) {
    const h = Number(colon[1]);
    const m = Number(colon[2]);
    const s = colon[3] ? Number(colon[3]) : 0;
    return validParsedMs(h * HOUR_MS + m * MINUTE_MS + s * SECOND_MS);
  }
  if (BARE_HOURS.test(text)) {
    return validParsedMs(Number(text) * HOUR_MS);
  }
  let cursor = 0;
  let totalMs = 0;
  let seenUnit: 'h' | 'm' | 's' | undefined;
  const used = new Set<'h' | 'm' | 's'>();
  while (cursor < text.length) {
    while (cursor < text.length && /[\s,]/.test(text[cursor] ?? '')) cursor += 1;
    if (cursor >= text.length) break;
    DURATION_TOKEN.lastIndex = cursor;
    const match = DURATION_TOKEN.exec(text);
    if (!match) return undefined;
    cursor = DURATION_TOKEN.lastIndex;
    if (match[3]) {
      if (seenUnit !== 'h' || used.has('m')) return undefined;
      used.add('m');
      seenUnit = 'm';
      totalMs += 30 * MINUTE_MS;
    } else if (match[4]) {
      // Allow trailing minutes after hours (`"1h 30"`, `"1시간 30"`).
      const mins = Number(match[4]);
      if (seenUnit !== 'h' || used.has('m') || mins >= 60) return undefined;
      used.add('m');
      seenUnit = 'm';
      totalMs += mins * MINUTE_MS;
    } else {
      const amount = Number(match[1]);
      const unitRaw = (match[2] ?? '').toLowerCase();
      const bucket: 'h' | 'm' | 's' =
        unitRaw === '시간' || unitRaw.startsWith('h')
          ? 'h'
          : unitRaw === '분' || unitRaw.startsWith('m')
            ? 'm'
            : 's';
      if (used.has(bucket)) return undefined;
      used.add(bucket);
      seenUnit = bucket;
      const factor = bucket === 'h' ? HOUR_MS : bucket === 'm' ? MINUTE_MS : SECOND_MS;
      totalMs += amount * factor;
    }
  }
  return used.size > 0 ? validParsedMs(totalMs) : undefined;
}

/** ISO weekday (`1` = Monday .. `7` = Sunday) for a calendar date. */
function isoWeekdayOf(date: CalendarDate): Weekday {
  const probe = new Date(0);
  probe.setUTCFullYear(
    Number(date.slice(0, 4)),
    Number(date.slice(5, 7)) - 1,
    Number(date.slice(8, 10)),
  );
  const day = probe.getUTCDay();
  return (day === 0 ? 7 : day) as Weekday;
}

/**
 * Computes the inclusive `[from, to]` millisecond bounds and local calendar
 * day span for `period` containing `anchor` in `timeZone`.
 *
 * Uses `startOfDay(nextPeriod) - 1` so DST 23h/25h days are handled accurately
 * and the inclusive `to` parameter never bleeds into the next period.
 */
export function periodBounds(
  anchor: CalendarDate,
  period: TimePeriod,
  timeZone: string,
  weekStart: Weekday,
): TimePeriodBounds {
  if (period === 'day') {
    return {
      from: startOfDay(anchor, timeZone),
      to: endOfDay(anchor, timeZone) - 1,
      firstDay: anchor,
      lastDay: anchor,
    };
  }
  if (period === 'week') {
    const offset = (isoWeekdayOf(anchor) - weekStart + 7) % 7;
    const firstDay = addDays(anchor, -offset);
    const lastDay = addDays(firstDay, 6);
    return {
      from: startOfDay(firstDay, timeZone),
      to: endOfDay(lastDay, timeZone) - 1,
      firstDay,
      lastDay,
    };
  }
  const year = Number(anchor.slice(0, 4));
  const month = Number(anchor.slice(5, 7));
  const firstDay = calendarDate(year, month, 1);
  const nextMonthFirst = calendarDate(year, month + 1, 1);
  const lastDay = addDays(nextMonthFirst, -1);
  return {
    from: startOfDay(firstDay, timeZone),
    to: startOfDay(nextMonthFirst, timeZone) - 1,
    firstDay,
    lastDay,
  };
}

/** Moves `anchor` backward (`-1`) or forward (`1`) by one `period`. */
export function shiftPeriod(anchor: CalendarDate, period: TimePeriod, delta: -1 | 1): CalendarDate {
  if (period === 'day') return addDays(anchor, delta);
  if (period === 'week') return addDays(anchor, delta * 7);
  const year = Number(anchor.slice(0, 4));
  const month = Number(anchor.slice(5, 7));
  const targetFirst = calendarDate(year, month + delta, 1);
  const targetYear = Number(targetFirst.slice(0, 4));
  const targetMonth = Number(targetFirst.slice(5, 7));
  const nextAfterTarget = calendarDate(targetYear, targetMonth + 1, 1);
  const daysInTarget = Number(addDays(nextAfterTarget, -1).slice(8, 10));
  const day = Math.min(Number(anchor.slice(8, 10)), daysInTarget);
  return calendarDate(targetYear, targetMonth, day);
}

/**
 * The milliseconds of `[startedAt, endedAt)` (a running entry: up to `now`) that fall in
 * the inclusive `[range.from, range.to]`, as the server counts an entry in a period: an
 * entry over midnight counts in each day the part it spent there.
 */
export function msInRange(
  entry: { startedAt: number; endedAt: number | null },
  now: number,
  range: { from: number; to: number },
): number {
  const end = Math.min(entry.endedAt ?? now, range.to + 1);
  return Math.max(0, end - Math.max(entry.startedAt, range.from));
}

/**
 * Adds a live running timer's time within `[range.from, range.to]` into a server
 * `summary` when it matches `filterKind`: the server lists a running timer in every
 * period it started by the end of, and counts it with `0` ms.
 */
export function liveSummary(
  summary: SummaryLike,
  active: RunningLike | null,
  now: number,
  range: { from: number; to: number },
  filterKind: TimeEntryKind | 'all' = 'all',
): SummaryLike {
  if (
    active?.endedAt !== null ||
    active.startedAt > range.to ||
    (filterKind !== 'all' && active.kind !== filterKind)
  ) {
    return summary;
  }
  const extra = msInRange(active, now, range);
  if (extra === 0) return summary;
  return {
    count: summary.count,
    totalMs: summary.totalMs + extra,
    byKind: {
      ...summary.byKind,
      [active.kind]: summary.byKind[active.kind] + extra,
    },
  };
}

/**
 * The instant the clocks of `timeZone` show `hour:minute` on `date`: read on the wall clock,
 * so a day of 23 or 25 hours (a change of the clocks) still gets its own `09:00`. A time the
 * clocks skip is moved past the gap; one they show twice is the first.
 */
export function wallClockTime(
  date: CalendarDate,
  hour: number,
  minute: number,
  timeZone: string,
): number {
  const at = new CalendarDateTime(
    Number(date.slice(0, 4)),
    Number(date.slice(5, 7)),
    Number(date.slice(8, 10)),
    hour,
    minute,
  );
  return toZoned(at, timeZone).toDate().getTime();
}

/** Formats an epoch ms instant as `YYYY-MM-DDTHH:MM` in `timeZone` for `<input type="datetime-local">`. */
export function toDateTimeInput(instant: number, timeZone: string): string {
  const formatter = new Intl.DateTimeFormat('en-u-ca-gregory-nu-latn', {
    timeZone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    hourCycle: 'h23',
  });
  const parts: Record<string, string> = {};
  for (const part of formatter.formatToParts(instant)) parts[part.type] = part.value;
  const hour = parts.hour === '24' ? '00' : (parts.hour ?? '00');
  return `${parts.year ?? '1970'}-${parts.month ?? '01'}-${parts.day ?? '01'}T${hour}:${parts.minute ?? '00'}`;
}

/** Parses a `YYYY-MM-DDTHH:MM` (or with `:SS`) input value in `timeZone` back to epoch ms. */
export function fromDateTimeInput(value: string, timeZone: string): number | undefined {
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?$/.exec(value.trim());
  if (!match) return undefined;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const hour = Number(match[4]);
  const minute = Number(match[5]);
  const second = match[6] ? Number(match[6]) : 0;
  if (
    year < 1 ||
    month < 1 ||
    month > 12 ||
    day < 1 ||
    day > 31 ||
    hour > 23 ||
    minute > 59 ||
    second > 59
  ) {
    return undefined;
  }
  const check = calendarDate(year, month, day);
  if (
    Number(check.slice(0, 4)) !== year ||
    Number(check.slice(5, 7)) !== month ||
    Number(check.slice(8, 10)) !== day
  ) {
    return undefined;
  }
  try {
    const dt = new CalendarDateTime(year, month, day, hour, minute, second);
    const ms = toZoned(dt, timeZone).toDate().getTime();
    return Number.isFinite(ms) && ms >= 0 && ms <= TIME_MAX_TIMESTAMP ? ms : undefined;
  } catch {
    return undefined;
  }
}

/** Formats a clock time (`HH:MM` or `h:mm a`) in `locale` and `timeZone`. */
export function formatClockTime(
  instant: number,
  locale: string,
  timeZone: string,
  hourCycle: HourCycle,
): string {
  return new Intl.DateTimeFormat(locale, {
    timeZone,
    hour: 'numeric',
    minute: '2-digit',
    hourCycle,
  }).format(instant);
}

/** Formats a calendar day heading in `locale` and `timeZone`. */
export function formatDayHeading(date: CalendarDate, locale: string, timeZone: string): string {
  return new Intl.DateTimeFormat(locale, {
    timeZone,
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    weekday: 'short',
  }).format(startOfDay(date, timeZone));
}

/** Formats the header label of a `day`, `week`, or `month` period. */
export function formatPeriodHeading(
  firstDay: CalendarDate,
  lastDay: CalendarDate,
  period: TimePeriod,
  locale: string,
  timeZone: string,
): string {
  const firstMs = startOfDay(firstDay, timeZone);
  if (period === 'day') return formatDayHeading(firstDay, locale, timeZone);
  if (period === 'month') {
    return new Intl.DateTimeFormat(locale, {
      timeZone,
      year: 'numeric',
      month: 'long',
    }).format(firstMs);
  }
  const lastMs = startOfDay(lastDay, timeZone);
  const crossYear = firstDay.slice(0, 4) !== lastDay.slice(0, 4);
  const startFmt = new Intl.DateTimeFormat(locale, {
    timeZone,
    ...(crossYear ? { year: 'numeric' } : {}),
    month: 'short',
    day: 'numeric',
  }).format(firstMs);
  const endFmt = new Intl.DateTimeFormat(locale, {
    timeZone,
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  }).format(lastMs);
  return `${startFmt} – ${endFmt}`;
}

/**
 * Groups entries (already ordered newest first) by their local calendar day in `timeZone`:
 * the day each started, or the period's first day (`from`) for one that ran into the
 * period from before it.
 */
export function groupEntriesByDay<T extends { startedAt: number }>(
  entries: readonly T[],
  timeZone: string,
  from = Number.NEGATIVE_INFINITY,
): { day: CalendarDate; entries: T[] }[] {
  const groups: { day: CalendarDate; entries: T[] }[] = [];
  for (const entry of entries) {
    const day = dateOfInstant(Math.max(entry.startedAt, from), timeZone);
    const tail = groups.at(-1);
    if (tail?.day === day) tail.entries.push(entry);
    else groups.push({ day, entries: [entry] });
  }
  return groups;
}
