/**
 * The dates of cards that repeat (`recurrence.ts`): the next due date of a card done, the
 * chain a due date is on, and how the next card repeats, as the server counts them
 * (`crates/model/src/recurrence.rs`), which the in-memory backend follows with these
 * functions: a month on from the 31st clamps to the last day of shorter months (Feb 28/29,
 * Apr 30), and each step is counted from the first date (`from`) so month-ends and leap days
 * stay anchored across chains.
 */
import { wallTimeOf, instantOfWallTime, occurrenceOf } from './date-entry.ts';
import {
  addDays,
  calendarDate,
  dateOfInstant,
  daysBetween,
  parseCalendarDate,
  type CalendarDate,
} from './dates.ts';
import {
  anew,
  normalizeWeekdays,
  weekdayRank,
  type Recurrence,
  type RecurrenceUnit,
  type RecurrenceWeekday,
} from './recurrence.ts';
import type { PropertyValue } from './wire-blocks.ts';
import type { StoredDateValue } from './wire.ts';

const MONTH_DAYS = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

function daysInMonth(year: number, month: number): number {
  const leap = (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0;
  return month === 2 && leap ? 29 : (MONTH_DAYS[month - 1] ?? 31);
}

/**
 * Whether a monthly chain counted from `date` falls on the last day of every month: only one
 * counted from a 31st, which each shorter month clamps to its last day. A chain keeps the
 * number of its first day, so one from April 30 goes on to May 30, and one from February 28
 * to March 28.
 */
export function keepsMonthEnd(date: CalendarDate): boolean {
  return Number(date.slice(8, 10)) === 31;
}

/** Zero-based Monday-first weekday index (0 = Mon .. 6 = Sun) of a calendar date. */
function weekdayIndex(date: CalendarDate): number {
  const utc = new Date(0);
  utc.setUTCFullYear(
    Number(date.slice(0, 4)),
    Number(date.slice(5, 7)) - 1,
    Number(date.slice(8, 10)),
  );
  return (utc.getUTCDay() + 6) % 7;
}

/** First date strictly after `after` matching `weekdays` in an `every`-week cycle from `anchor`. */
function firstAfterByWeekday(
  anchor: CalendarDate,
  after: CalendarDate,
  every: number,
  weekdays: readonly RecurrenceWeekday[],
): CalendarDate | undefined {
  const sorted = normalizeWeekdays('week', weekdays);
  if (!sorted) return undefined;
  const anchorMon = addDays(anchor, -weekdayIndex(anchor));
  const afterNext = addDays(after, 1);
  const afterMon = addDays(afterNext, -weekdayIndex(afterNext));
  const weeksSince = Math.trunc(daysBetween(anchorMon, afterMon) / 7);
  const baseK = weeksSince <= 0 ? 0 : Math.ceil(weeksSince / every);
  for (let delta = 0; delta < 2; delta += 1) {
    const weekMon = parseCalendarDate(addDays(anchorMon, (baseK + delta) * every * 7));
    if (!weekMon) return undefined;
    for (const wd of sorted) {
      const candidate = parseCalendarDate(addDays(weekMon, weekdayRank(wd)));
      if (candidate && candidate > after) return candidate;
    }
  }
  return undefined;
}

/** `count` steps of the recurrence after `date`; undefined past the year 9999. */
function stepsAfter(
  date: CalendarDate,
  recurrence: Recurrence,
  count: number,
): CalendarDate | undefined {
  const units = recurrence.every * count;
  if (recurrence.unit === 'day' || recurrence.unit === 'week') {
    const moved = addDays(date, recurrence.unit === 'day' ? units : units * 7);
    return parseCalendarDate(moved);
  }
  const months = recurrence.unit === 'month' ? units : units * 12;
  const total = Number(date.slice(0, 4)) * 12 + Number(date.slice(5, 7)) - 1 + months;
  const year = Math.floor(total / 12);
  const month = (total % 12) + 1;
  if (year > 9999) return undefined;
  const day = Math.min(Number(date.slice(8, 10)), daysInMonth(year, month));
  return calendarDate(year, month, day);
}

/** Whole units from `anchor` to `today`, at most as many as there are. */
function unitsBetween(anchor: CalendarDate, today: CalendarDate, unit: RecurrenceUnit): number {
  if (unit === 'day') return daysBetween(anchor, today);
  if (unit === 'week') return Math.trunc(daysBetween(anchor, today) / 7);
  const part = (date: CalendarDate, from: number, to: number): number =>
    Number(date.slice(from, to));
  const months =
    (part(today, 0, 4) - part(anchor, 0, 4)) * 12 +
    (part(today, 5, 7) - part(anchor, 5, 7)) -
    (part(today, 8, 10) < part(anchor, 8, 10) ? 1 : 0);
  return unit === 'month' ? months : Math.trunc(months / 12);
}

/** The first date after `today` a whole number of steps (one at least) after `anchor`. */
function firstAfter(
  recurrence: Recurrence,
  anchor: CalendarDate,
  today: CalendarDate,
): CalendarDate | undefined {
  const whole = unitsBetween(anchor, today, recurrence.unit);
  let count = Math.max(1, Math.trunc(whole / recurrence.every) - 1);
  for (let tries = 0; tries < 4; tries += 1) {
    const date = stepsAfter(anchor, recurrence, count);
    if (date === undefined) return undefined;
    if (date > today) return date;
    count += 1;
  }
  return undefined;
}

function storedDue(due: PropertyValue | undefined): Partial<StoredDateValue> {
  return typeof due === 'object' && !Array.isArray(due) ? due : {};
}

/** The day a due value begins on in `timeZone`: its first date, or the day of its time. */
export function dueDateOf(
  due: PropertyValue | undefined,
  timeZone: string,
): CalendarDate | undefined {
  const { from } = storedDue(due);
  if (typeof from === 'string') return parseCalendarDate(from);
  return typeof from === 'number' ? wallTimeOf(from, timeZone).date : undefined;
}

/**
 * Whether a card due `due` (in `timeZone`'s days) is due on a date of the chain `recurrence`
 * counts from (`from`): its first date, or a whole number of steps after it, as the server's
 * `Recurrence::is_on_chain`. A due date moved onto its chain (the undo of a completion that
 * advanced the card in place gives the date before back) keeps the chain; any other starts it
 * anew. Never for a rule counted from the day it is done.
 */
export function isOnChain(
  recurrence: Recurrence,
  due: PropertyValue | undefined,
  timeZone: string,
): boolean {
  const { from } = recurrence;
  if (from === undefined || recurrence.anchor !== 'due') return false;
  const day = dueDateOf(due, timeZone);
  if (day === undefined || day < from) return false;
  if (day === from) return true;
  const before = parseCalendarDate(addDays(day, -1));
  if (before === undefined) return false;
  const weekdays = normalizeWeekdays(recurrence.unit, recurrence.byWeekday);
  const next = weekdays
    ? firstAfterByWeekday(from, before, recurrence.every, weekdays)
    : firstAfter(recurrence, from, before);
  return next === day;
}

/** What the steps after a card due `old` count from: its chain's first, unless that is after it. */
function originOf(recurrence: Recurrence, old: CalendarDate): CalendarDate {
  return recurrence.from !== undefined && recurrence.from <= old ? recurrence.from : old;
}

/**
 * How the next card repeats, after a card due `due` (in `timeZone`'s days),
 * as the server hands it on: counted from the due date, from the first date
 * of the chain, `due`'s own for its first card; from the day it is done, from
 * nothing.
 */
export function handedOn(
  recurrence: Recurrence,
  due: PropertyValue | undefined,
  timeZone: string,
): Recurrence {
  const base = anew(recurrence);
  const old = recurrence.anchor === 'due' ? dueDateOf(due, timeZone) : undefined;
  const origin = old ? originOf(recurrence, old) : undefined;
  const keepOrigin = origin && (!base.until || origin <= base.until) ? origin : undefined;
  return { ...base, ...(keepOrigin ? { from: keepOrigin } : {}) };
}

/**
 * The next date of a card counted from the day it is done, completed on `today`, as the
 * server's `next_from_done`: one step on; on chosen weekdays, the first of them after today
 * when it repeats every week, else the first of them in the week `every` weeks after today's.
 */
function nextFromDone(
  recurrence: Recurrence,
  today: CalendarDate,
  weekdays: readonly RecurrenceWeekday[] | undefined,
): CalendarDate | undefined {
  const first = weekdays?.[0];
  if (first === undefined) return stepsAfter(today, recurrence, 1);
  if (recurrence.every === 1) return firstAfterByWeekday(today, today, 1, weekdays ?? []);
  return parseCalendarDate(
    addDays(today, recurrence.every * 7 - weekdayIndex(today) + weekdayRank(first)),
  );
}

function nextOccurrenceDate(
  recurrence: Recurrence,
  old: CalendarDate | undefined,
  today: CalendarDate,
): CalendarDate | undefined {
  const weekdays = normalizeWeekdays(recurrence.unit, recurrence.byWeekday);
  let next: CalendarDate | undefined;
  if (recurrence.anchor === 'done') {
    next = nextFromDone(recurrence, today, weekdays);
  } else if (old !== undefined) {
    const origin = originOf(recurrence, old);
    const floor = today > old ? today : old;
    next = weekdays
      ? firstAfterByWeekday(origin, floor, recurrence.every, weekdays)
      : firstAfter(recurrence, origin, floor);
  } else {
    next = weekdays
      ? firstAfterByWeekday(today, today, recurrence.every, weekdays)
      : stepsAfter(today, recurrence, 1);
  }
  if (!next) return undefined;
  if (recurrence.until !== undefined && next > recurrence.until) return undefined;
  return next;
}

/**
 * The due value of the next occurrence, as the server gives it: of the kind
 * the completed card's is (a date, a range, a time), moved on as the rule
 * says; a range keeps its length, a time its time of day in `timeZone`.
 * Returns `undefined` when `until` would be exceeded or past the year 9999.
 */
export function nextDueValue(
  recurrence: Recurrence,
  due: PropertyValue | undefined,
  now: number,
  timeZone: string,
): StoredDateValue | undefined {
  const today = dateOfInstant(now, timeZone);
  const stored = storedDue(due);
  if (typeof stored.from === 'string') {
    const old = parseCalendarDate(stored.from);
    const next = old ? nextOccurrenceDate(recurrence, old, today) : undefined;
    if (!old || !next) return undefined;
    if (typeof stored.to !== 'string') return { from: next };
    const end = parseCalendarDate(stored.to);
    const moved = end && parseCalendarDate(addDays(end, daysBetween(old, next)));
    return moved ? { from: next, to: moved } : undefined;
  }
  if (typeof stored.from === 'number') {
    const wall = wallTimeOf(stored.from, timeZone);
    const next = nextOccurrenceDate(recurrence, wall.date, today);
    if (!next) return undefined;
    // The clocks read to the minute; the seconds of the time stay as they were.
    const seconds = ((stored.from % 60_000) + 60_000) % 60_000;
    const from =
      instantOfWallTime({ ...wall, date: next }, timeZone, occurrenceOf(stored.from, timeZone)) +
      seconds;
    if (typeof stored.to !== 'number') return { from };
    return { from, to: stored.to + (from - stored.from) };
  }
  const first = nextOccurrenceDate(recurrence, undefined, today);
  return first ? { from: first } : undefined;
}
