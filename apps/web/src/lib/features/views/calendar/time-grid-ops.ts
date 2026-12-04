/**
 * Pure time-grid constants, DST-safe wall-clock instant conversion, day
 * clipping, slot creation, move/resize math, and continuation-segment drag
 * projection for the calendar time grid.
 *
 * Nothing here reads the device clock or time zone: the reader's IANA time
 * zone is always an explicit parameter.
 */
import {
  instantOfWallTime,
  occurrenceOf,
  wallTimeOf,
  type Occurrence,
} from '$lib/logic/date-entry.ts';
import {
  addDays,
  dateOfInstant,
  daysBetween,
  endOfDay,
  startOfDay,
  type CalendarDate,
  type DateValue,
} from '$lib/logic/dates.ts';

export const HOURS_PER_DAY = 24;
export const MINUTES_PER_DAY = HOURS_PER_DAY * 60;
export const HOUR_HEIGHT_PX = 60;
export const GRID_HEIGHT_PX = HOURS_PER_DAY * HOUR_HEIGHT_PX;
/** Initial scroll anchor: 08:00 on the 00:00–24:00 grid. */
export const INITIAL_SCROLL_HOUR = 8;
/** Default timed block duration when a card carries `from` without `to` (1 hour). */
export const DEFAULT_DURATION_MINUTES = 60;
export const DEFAULT_DURATION_MS = DEFAULT_DURATION_MINUTES * 60_000;
/** Drag/resize snapping interval in minutes. */
export const SNAP_MINUTES = 15;
/** Single-click slot snapping interval in minutes. */
export const CLICK_SNAP_MINUTES = 30;
/** Minimum duration for a resized or dragged timed block in minutes. */
export const MIN_DURATION_MINUTES = 15;
/** Minimum rendered visual span in minutes (aligned with the 15-min snap interval). */
export const MIN_VISUAL_MINUTES = 15;

/** One timed card segment placed on a single visible day column. */
export interface TimedBlock {
  id: string;
  date: CalendarDate;
  /** Wall-clock start minute within `date` (`0`..`1439`). */
  startMin: number;
  /** Wall-clock end minute within `date` (`1`..`1440`, always `> startMin`). */
  endMin: number;
  /** Underlying start instant of the card. */
  startInstant: number;
  /** Effective end instant (`to`, or `from + 1h` when `to` is absent). */
  endInstant: number;
  /** Whether the stored value explicitly has a `to` instant. */
  hasExplicitEnd: boolean;
  /** Card began before `date` (00:00). */
  continuesBefore: boolean;
  /** Card continues past `date` (24:00). */
  continuesAfter: boolean;
  /** 0-based overlap column within its connected cluster. */
  column: number;
  /** How many contiguous overlap columns this block spans (`>= 1`). */
  colSpan: number;
  /** Total overlap columns in its connected cluster (`>= 1`). */
  columnCount: number;
}

/** Input segment before overlap column packing. */
export interface TimedSegmentInput {
  id: string;
  date: CalendarDate;
  startMin: number;
  endMin: number;
  startInstant: number;
  endInstant: number;
  hasExplicitEnd: boolean;
  continuesBefore: boolean;
  continuesAfter: boolean;
  order: number;
}

/** Result of projecting a dragged timed block (first or continuation segment) onto a target column. */
export interface MovedBlockProjection {
  /** Underlying start day to commit via `movedTimeValue`. */
  targetDate: CalendarDate;
  /** Underlying start minute (`0`..`1425`) to commit via `movedTimeValue`. */
  targetStartMin: number;
  /** True when the drag leaves the event at its original start day and wall-clock minute. */
  unchanged: boolean;
  /** Visual preview column date and clipped wall-clock bounds matching the committed duration. */
  previewDate: CalendarDate;
  previewStartMin: number;
  previewEndMin: number;
}

/** Converts minutes to pixels on the time grid using `HOUR_HEIGHT_PX`. */
export function minutesToPx(minutes: number): number {
  return (minutes * HOUR_HEIGHT_PX) / 60;
}

/**
 * Converts `(date, minuteOfDay)` in `timeZone` to an epoch millisecond instant.
 * `minuteOfDay === 1440` represents midnight at the start of the next day.
 */
export function instantAtMinute(
  date: CalendarDate,
  minuteOfDay: number,
  timeZone: string,
  occurrence: Occurrence = 'earlier',
): number {
  const clamped = Math.max(0, Math.min(MINUTES_PER_DAY, Math.round(minuteOfDay)));
  if (clamped >= MINUTES_PER_DAY) return startOfDay(addDays(date, 1), timeZone);
  return instantOfWallTime(
    { date, hour: Math.floor(clamped / 60), minute: clamped % 60 },
    timeZone,
    occurrence,
  );
}

/** Clamps and rounds a minute value to the nearest multiple of `step`. */
export function snapMinute(rawMinute: number, step: number = SNAP_MINUTES): number {
  const rounded = Math.round(rawMinute / step) * step;
  return Math.max(0, Math.min(MINUTES_PER_DAY, rounded));
}

/** Converts a vertical pixel offset inside the 24-hour grid into raw minutes (`0`..`1440`). */
export function minuteFromOffsetY(offsetY: number, gridHeight: number): number {
  if (gridHeight <= 0 || !Number.isFinite(offsetY)) return 0;
  return Math.max(0, Math.min(MINUTES_PER_DAY, (offsetY / gridHeight) * MINUTES_PER_DAY));
}

/** Projects one timed interval `[startInstant, endInstant)` onto a specific day's wall-clock minutes. */
export function clipTimedToDay(
  id: string,
  date: CalendarDate,
  dayStart: number,
  dayEnd: number,
  startInstant: number,
  endInstant: number,
  hasExplicitEnd: boolean,
  order: number,
  timeZone: string,
): TimedSegmentInput | undefined {
  if (startInstant >= dayEnd || endInstant <= dayStart) return undefined;
  const continuesBefore = startInstant < dayStart;
  const continuesAfter = endInstant > dayEnd;

  let startMin: number;
  if (continuesBefore) {
    startMin = 0;
  } else {
    const wall = wallTimeOf(startInstant, timeZone);
    startMin = wall.date === date ? wall.hour * 60 + wall.minute : 0;
  }

  let endMin: number;
  if (continuesAfter || endInstant === dayEnd) {
    endMin = MINUTES_PER_DAY;
  } else {
    const wall = wallTimeOf(endInstant, timeZone);
    endMin = wall.date === date ? wall.hour * 60 + wall.minute : MINUTES_PER_DAY;
  }

  // Across a fall-back repeated hour (e.g. 01:30 EDT -> 01:30 EST), wall-clock
  // endMin can be <= startMin even though endInstant > startInstant.
  if (endMin <= startMin) {
    const realMinutes = Math.max(
      MIN_VISUAL_MINUTES,
      Math.round((endInstant - startInstant) / 60_000),
    );
    endMin = Math.min(MINUTES_PER_DAY, startMin + realMinutes);
    if (endMin <= startMin) startMin = Math.max(0, endMin - 1);
  }

  return {
    id,
    date,
    startMin,
    endMin,
    startInstant,
    endInstant,
    hasExplicitEnd,
    continuesBefore,
    continuesAfter,
    order,
  };
}

/** Guarantees a timed `DateValue` has `to > from` even across a DST spring-forward gap. */
function timedRangeValue(
  date: CalendarDate,
  startMin: number,
  endMin: number,
  timeZone: string,
  minMinutes: number,
): DateValue {
  const from = instantAtMinute(date, startMin, timeZone);
  const candidateTo = instantAtMinute(date, endMin, timeZone);
  const fallbackMs = Math.max(minMinutes, endMin - startMin) * 60_000;
  const to = candidateTo > from ? candidateTo : from + fallbackMs;
  return { from: { instant: from }, to: { instant: to } };
}

/** Computes a snapped 1-hour timed range for clicking an empty time slot. */
export function slotRangeFromClick(
  date: CalendarDate,
  clickMin: number,
  timeZone: string,
  snap: number = CLICK_SNAP_MINUTES,
): { startMin: number; endMin: number; value: DateValue } {
  const clamped = Math.max(0, Math.min(MINUTES_PER_DAY - 1, clickMin));
  const rawStart = Math.floor(clamped / snap) * snap;
  const startMin = Math.min(MINUTES_PER_DAY - snap, rawStart);
  const endMin = Math.min(MINUTES_PER_DAY, startMin + DEFAULT_DURATION_MINUTES);
  return { startMin, endMin, value: timedRangeValue(date, startMin, endMin, timeZone, snap) };
}

/** Computes a snapped `from`~`to` timed range from dragging vertically in a day column. */
export function slotRangeFromDrag(
  date: CalendarDate,
  anchorMin: number,
  currentMin: number,
  timeZone: string,
  snap: number = SNAP_MINUTES,
): { startMin: number; endMin: number; value: DateValue } {
  const anchorSlot = Math.max(
    0,
    Math.min(MINUTES_PER_DAY - snap, Math.floor(anchorMin / snap) * snap),
  );
  let startMin: number;
  let endMin: number;
  if (currentMin >= anchorSlot) {
    startMin = anchorSlot;
    const ceiled = Math.ceil(currentMin / snap) * snap;
    endMin = Math.min(MINUTES_PER_DAY, Math.max(startMin + snap, ceiled));
  } else {
    startMin = Math.max(0, Math.floor(currentMin / snap) * snap);
    endMin = Math.min(MINUTES_PER_DAY, anchorSlot + snap);
  }
  return { startMin, endMin, value: timedRangeValue(date, startMin, endMin, timeZone, snap) };
}

/**
 * Moves a card's value to start on `targetDay` at `targetStartMin` (wall-clock
 * minutes in `timeZone`), preserving its real duration in milliseconds when it
 * already carries `to` and preserving its DST fall-back occurrence (`earlier`
 * vs `later`). Moving an all-day or empty card onto the time grid converts it
 * to a 1-hour timed block.
 */
export function movedTimeValue(
  value: DateValue,
  targetDay: CalendarDate,
  targetStartMin: number,
  timeZone: string,
): DateValue {
  const clampedStart = Math.max(
    0,
    Math.min(MINUTES_PER_DAY - MIN_DURATION_MINUTES, targetStartMin),
  );
  const occurrence: Occurrence =
    value.from?.instant !== undefined ? occurrenceOf(value.from.instant, timeZone) : 'earlier';
  const from = instantAtMinute(targetDay, clampedStart, timeZone, occurrence);
  if (value.from?.instant === undefined) {
    return { from: { instant: from }, to: { instant: from + DEFAULT_DURATION_MS } };
  }
  if (value.to?.instant === undefined || value.to.instant <= value.from.instant) {
    return { from: { instant: from } };
  }
  const durationMs = value.to.instant - value.from.instant;
  return { from: { instant: from }, to: { instant: from + durationMs } };
}

/**
 * Resizes the end of a timed card to `(endDay, targetEndMin)` in `timeZone`,
 * supporting overnight `00:00` endings, preserving DST fall-back occurrences
 * (`earlier` vs `later`) including duration-padded same-day fall-back blocks,
 * and enforcing a minimum duration of `minMinutes` against resolved instants.
 */
export function resizedTimeValue(
  value: DateValue,
  endDay: CalendarDate,
  targetEndMin: number,
  timeZone: string,
  minMinutes: number = MIN_DURATION_MINUTES,
): DateValue {
  const from = value.from?.instant;
  if (from === undefined) return value;
  const clampedEnd = Math.max(0, Math.min(MINUTES_PER_DAY, targetEndMin));
  const minMs = minMinutes * 60_000;

  if (value.to?.instant !== undefined && value.to.instant > from) {
    const startWall = wallTimeOf(from, timeZone);
    const endWall = wallTimeOf(value.to.instant, timeZone);
    if (startWall.date === endDay && endWall.date === endDay) {
      const startWallMin = startWall.hour * 60 + startWall.minute;
      const endWallMin = endWall.hour * 60 + endWall.minute;
      if (endWallMin <= startWallMin) {
        const to = from + Math.max(minMinutes, clampedEnd - startWallMin) * 60_000;
        return { from: { instant: from }, to: { instant: to } };
      }
    }
  }

  const preferredOccurrence: Occurrence =
    (value.to?.instant !== undefined &&
      value.to.instant > from &&
      occurrenceOf(value.to.instant, timeZone) === 'later') ||
    (dateOfInstant(from, timeZone) === endDay && occurrenceOf(from, timeZone) === 'later')
      ? 'later'
      : 'earlier';
  let candidate = instantAtMinute(endDay, clampedEnd, timeZone, preferredOccurrence);
  if (candidate < from + minMs && preferredOccurrence === 'earlier') {
    const laterCandidate = instantAtMinute(endDay, clampedEnd, timeZone, 'later');
    if (laterCandidate >= from + minMs) candidate = laterCandidate;
  }
  const to = Math.max(from + minMs, candidate);
  return { from: { instant: from }, to: { instant: to } };
}

/**
 * Translates a drag of either the first segment or a continuation segment
 * (`continuesBefore === true`) back to the event's underlying `startInstant`,
 * and projects the full duration `(endInstant - startInstant)` onto the target
 * day column so the drag preview matches the committed result.
 */
export function projectMovedBlock(
  initial: TimedBlock,
  originPointerMin: number,
  hitDate: CalendarDate,
  hitPointerMin: number,
  timeZone: string,
  snap: number = SNAP_MINUTES,
): MovedBlockProjection {
  const originWall = wallTimeOf(initial.startInstant, timeZone);
  const originStartDate = originWall.date;
  const originStartMin = originWall.hour * 60 + originWall.minute;
  const sliceDuration = Math.max(MIN_DURATION_MINUTES, initial.endMin - initial.startMin);

  let targetDate: CalendarDate;
  let targetStartMin: number;

  if (initial.continuesBefore) {
    const clampedOriginPointer = Math.max(0, Math.min(initial.endMin, originPointerMin));
    const grabOffsetMin =
      daysBetween(originStartDate, initial.date) * MINUTES_PER_DAY +
      clampedOriginPointer -
      originStartMin;
    const snappedTotalMin = Math.round((hitPointerMin - grabOffsetMin) / snap) * snap;
    const dayShift = Math.floor(snappedTotalMin / MINUTES_PER_DAY);
    targetDate = addDays(hitDate, dayShift);
    targetStartMin = snappedTotalMin - dayShift * MINUTES_PER_DAY;
  } else {
    const grabOffsetMin = Math.max(0, Math.min(sliceDuration, originPointerMin - initial.startMin));
    targetDate = hitDate;
    targetStartMin = Math.max(
      0,
      Math.min(
        MINUTES_PER_DAY - MIN_DURATION_MINUTES,
        snapMinute(hitPointerMin - grabOffsetMin, snap),
      ),
    );
  }

  const unchanged = targetDate === originStartDate && targetStartMin === originStartMin;
  const durationMs = Math.max(
    MIN_DURATION_MINUTES * 60_000,
    initial.endInstant - initial.startInstant,
  );
  const occurrence = occurrenceOf(initial.startInstant, timeZone);
  const candidateStart = instantAtMinute(targetDate, targetStartMin, timeZone, occurrence);
  const candidateEnd = candidateStart + durationMs;

  const onHit = clipTimedToDay(
    initial.id,
    hitDate,
    startOfDay(hitDate, timeZone),
    endOfDay(hitDate, timeZone),
    candidateStart,
    candidateEnd,
    initial.hasExplicitEnd,
    0,
    timeZone,
  );
  if (onHit) {
    return {
      targetDate,
      targetStartMin,
      unchanged,
      previewDate: hitDate,
      previewStartMin: onHit.startMin,
      previewEndMin: onHit.endMin,
    };
  }

  const onStart = clipTimedToDay(
    initial.id,
    targetDate,
    startOfDay(targetDate, timeZone),
    endOfDay(targetDate, timeZone),
    candidateStart,
    candidateEnd,
    initial.hasExplicitEnd,
    0,
    timeZone,
  );
  return {
    targetDate,
    targetStartMin,
    unchanged,
    previewDate: targetDate,
    previewStartMin: onStart?.startMin ?? targetStartMin,
    previewEndMin:
      onStart?.endMin ?? Math.min(MINUTES_PER_DAY, targetStartMin + MIN_DURATION_MINUTES),
  };
}
