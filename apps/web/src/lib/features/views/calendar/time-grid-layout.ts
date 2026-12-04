/**
 * Pure time-grid layout, overlap column packing, all-day lane placement, and
 * current-time indicator coordinates for the day and week time-grid calendar
 * modes.
 *
 * Nothing here reads the device clock or time zone: the reader's IANA time
 * zone is always an explicit parameter, so identical inputs produce identical
 * coordinates under UTC, Asia/Seoul, America/New_York, and Pacific/Kiritimati.
 */
import { compareSpans, type Segment, type Span } from '$lib/logic/calendar.ts';
import { wallTimeOf } from '$lib/logic/date-entry.ts';
import { daysBetween, endOfDay, startOfDay, type CalendarDate } from '$lib/logic/dates.ts';
import { cardProperty, parseDateValue, type Card, type PropertyTemplate } from '$lib/logic/wire.ts';

import {
  DEFAULT_DURATION_MS,
  MIN_VISUAL_MINUTES,
  MINUTES_PER_DAY,
  clipTimedToDay,
  type TimedBlock,
  type TimedSegmentInput,
} from './time-grid-ops.ts';

export {
  CLICK_SNAP_MINUTES,
  DEFAULT_DURATION_MINUTES,
  DEFAULT_DURATION_MS,
  GRID_HEIGHT_PX,
  HOUR_HEIGHT_PX,
  HOURS_PER_DAY,
  INITIAL_SCROLL_HOUR,
  MIN_DURATION_MINUTES,
  MIN_VISUAL_MINUTES,
  MINUTES_PER_DAY,
  SNAP_MINUTES,
  clipTimedToDay,
  instantAtMinute,
  minuteFromOffsetY,
  minutesToPx,
  movedTimeValue,
  projectMovedBlock,
  resizedTimeValue,
  slotRangeFromClick,
  slotRangeFromDrag,
  snapMinute,
  type MovedBlockProjection,
  type TimedBlock,
  type TimedSegmentInput,
} from './time-grid-ops.ts';

/** Partitioned layout of cards across the visible columns of a time grid. */
export interface TimeGridLayout {
  /** All-day (`Point::Date`, or non-writable date property) segments in the top strip. */
  allDay: Segment[];
  /** Number of all-day rows needed (`>= 0`). */
  allDayLanes: number;
  /** Per-day timed blocks packed into non-overlapping columns, keyed by `CalendarDate`. */
  byDay: Map<CalendarDate, TimedBlock[]>;
}

/** Position of the current-time horizontal red indicator line. */
export interface NowPosition {
  dayIndex: number;
  date: CalendarDate;
  /** Wall-clock minute of day (`0`..`1439`). */
  minute: number;
}

/** Current-time indicator coordinates if `nowMs` falls on one of the displayed `days`. */
export function nowPosition(
  nowMs: number,
  days: readonly CalendarDate[],
  timeZone: string,
): NowPosition | undefined {
  const wall = wallTimeOf(nowMs, timeZone);
  const dayIndex = days.indexOf(wall.date);
  if (dayIndex === -1) return undefined;
  return { dayIndex, date: wall.date, minute: wall.hour * 60 + wall.minute };
}

/**
 * Lays out all-day spans across an arbitrary number of visible days (1, 3, or 7),
 * assigning each span the topmost free row across its columns.
 */
export function layAllDay(days: readonly CalendarDate[], spans: readonly Span[]): Segment[] {
  const start = days[0];
  const end = days.at(-1);
  const count = days.length;
  if (!start || !end || count === 0) return [];
  const here = spans
    .map((span, order) => ({ span, order }))
    .filter(({ span }) => span.first <= end && span.last >= start)
    .sort((a, b) => compareSpans(a.span, b.span) || a.order - b.order);
  const taken: boolean[][] = [];
  return here.map(({ span }) => {
    const column = Math.max(0, daysBetween(start, span.first));
    const until = Math.min(count - 1, daysBetween(start, span.last));
    let lane = 0;
    const free = (row: boolean[] | undefined): boolean =>
      !row || row.slice(column, until + 1).every((cell) => !cell);
    while (!free(taken[lane])) lane += 1;
    const row = (taken[lane] ??= Array.from({ length: count }, () => false));
    for (let at = column; at <= until; at += 1) row[at] = true;
    return {
      id: span.id,
      lane,
      column,
      length: until - column + 1,
      fromBefore: span.first < start,
      toAfter: span.last > end,
    };
  });
}

/** Rendered bottom extent of a block in minutes, accounting for `MIN_VISUAL_MINUTES`. */
function visualEnd(item: Pick<TimedSegmentInput, 'startMin' | 'endMin'>): number {
  return Math.min(MINUTES_PER_DAY, Math.max(item.endMin, item.startMin + MIN_VISUAL_MINUTES));
}

/**
 * Packs a single day's timed segments into non-overlapping columns.
 *
 * Connected overlap clusters are solved independently so an isolated event
 * occupies 100% width (`columnCount: 1`). Collision packing uses `visualEnd` so
 * rendered boxes (minimum `MIN_VISUAL_MINUTES`) never visually cover adjacent
 * blocks or resize handles. Within each cluster, blocks take the leftmost free
 * column and then expand rightward across any adjacent columns that hold no
 * overlapping block.
 */
export function layoutDayBlocks(inputs: readonly TimedSegmentInput[]): TimedBlock[] {
  if (inputs.length === 0) return [];
  const sorted = [...inputs].sort(
    (a, b) =>
      a.startMin - b.startMin ||
      visualEnd(b) - b.startMin - (visualEnd(a) - a.startMin) ||
      a.startInstant - b.startInstant ||
      a.order - b.order ||
      a.id.localeCompare(b.id),
  );

  // Partition into connected overlap clusters using rendered visual extents.
  const clusters: TimedSegmentInput[][] = [];
  let current: TimedSegmentInput[] = [];
  let clusterEnd = -1;
  for (const item of sorted) {
    const end = visualEnd(item);
    if (current.length > 0 && item.startMin >= clusterEnd) {
      clusters.push(current);
      current = [];
      clusterEnd = -1;
    }
    current.push(item);
    clusterEnd = Math.max(clusterEnd, end);
  }
  if (current.length > 0) clusters.push(current);

  const result: TimedBlock[] = [];
  for (const cluster of clusters) {
    const colEnds: number[] = [];
    const byColumn: TimedSegmentInput[][] = [];
    const placed: { item: TimedSegmentInput; column: number }[] = [];

    for (const item of cluster) {
      const end = visualEnd(item);
      let col = colEnds.findIndex((colEnd) => colEnd <= item.startMin);
      if (col === -1) {
        col = colEnds.length;
        colEnds.push(end);
        byColumn.push([]);
      } else {
        colEnds[col] = end;
      }
      byColumn[col]?.push(item);
      placed.push({ item, column: col });
    }

    const columnCount = colEnds.length;
    for (const { item, column } of placed) {
      const itemEnd = visualEnd(item);
      let colSpan = 1;
      for (let next = column + 1; next < columnCount; next += 1) {
        const blocked = byColumn[next]?.some(
          (other) => other.startMin < itemEnd && visualEnd(other) > item.startMin,
        );
        if (blocked) break;
        colSpan += 1;
      }
      result.push({
        id: item.id,
        date: item.date,
        startMin: item.startMin,
        endMin: item.endMin,
        startInstant: item.startInstant,
        endInstant: item.endInstant,
        hasExplicitEnd: item.hasExplicitEnd,
        continuesBefore: item.continuesBefore,
        continuesAfter: item.continuesAfter,
        column,
        colSpan,
        columnCount,
      });
    }
  }
  return result;
}

/**
 * Actual clipped wall-clock endpoint minutes (`0`..`1440`) for formatting a
 * block's visible and ARIA time range. Unlike `TimedBlock.endMin` (which may be
 * padded for visual box height across a repeated DST hour), this always reflects
 * the actual clipped `startInstant`/`endInstant` in `timeZone`.
 */
export function blockLabelMinutes(
  block: Pick<
    TimedBlock,
    'date' | 'startInstant' | 'endInstant' | 'continuesBefore' | 'continuesAfter'
  >,
  timeZone: string,
): { startMin: number; endMin: number } {
  let startMin: number;
  if (block.continuesBefore) {
    startMin = 0;
  } else {
    const wall = wallTimeOf(block.startInstant, timeZone);
    startMin = wall.date === block.date ? wall.hour * 60 + wall.minute : 0;
  }

  let endMin: number;
  if (block.continuesAfter) {
    endMin = MINUTES_PER_DAY;
  } else {
    const wall = wallTimeOf(block.endInstant, timeZone);
    endMin = wall.date === block.date ? wall.hour * 60 + wall.minute : MINUTES_PER_DAY;
  }

  return { startMin, endMin };
}

/**
 * Separates cards into all-day strip segments (`Point::Date` or non-date
 * properties) and per-day timed blocks (`Point::Time`), laying out both.
 */
export function buildTimeGridLayout(
  cards: readonly Card[],
  spans: readonly Span[],
  template: PropertyTemplate | undefined,
  days: readonly CalendarDate[],
  timeZone: string,
): TimeGridLayout {
  const byDayInputs = new Map<CalendarDate, TimedSegmentInput[]>(days.map((day) => [day, []]));
  const dayBounds = days.map((date) => ({
    date,
    start: startOfDay(date, timeZone),
    end: endOfDay(date, timeZone),
  }));

  const allDaySpans: Span[] = [];
  const cardById = new Map(cards.map((card, index) => [card.id, { card, order: index }]));

  for (const span of spans) {
    const entry = cardById.get(span.id);
    if (!entry) continue;
    if (template?.type !== 'date') {
      allDaySpans.push(span);
      continue;
    }
    const parsed = parseDateValue(cardProperty(entry.card, template.id));
    if (parsed.from?.instant === undefined) {
      allDaySpans.push(span);
      continue;
    }
    const startInstant = parsed.from.instant;
    const hasExplicitEnd = parsed.to?.instant !== undefined && parsed.to.instant > startInstant;
    const endInstant = hasExplicitEnd
      ? (parsed.to?.instant ?? startInstant + DEFAULT_DURATION_MS)
      : startInstant + DEFAULT_DURATION_MS;

    for (const bound of dayBounds) {
      const clipped = clipTimedToDay(
        span.id,
        bound.date,
        bound.start,
        bound.end,
        startInstant,
        endInstant,
        hasExplicitEnd,
        entry.order,
        timeZone,
      );
      if (clipped) byDayInputs.get(bound.date)?.push(clipped);
    }
  }

  const allDay = layAllDay(days, allDaySpans);
  const allDayLanes = allDay.reduce((max, seg) => Math.max(max, seg.lane + 1), 0);
  const byDay = new Map<CalendarDate, TimedBlock[]>();
  for (const day of days) {
    byDay.set(day, layoutDayBlocks(byDayInputs.get(day) ?? []));
  }
  return { allDay, allDayLanes, byDay };
}
