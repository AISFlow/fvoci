/**
 * DOM hit-testing helpers for `TimeGridDrag`: resolves the time column, all-day
 * cell, bar grip, and snapped default timed slot under a viewport pointer.
 */
import type { BarGrip } from '$lib/logic/calendar.ts';
import type { CalendarDate } from '$lib/logic/dates.ts';
import type { Point } from '$lib/logic/drop-target.ts';

import {
  DEFAULT_DURATION_MINUTES,
  MINUTES_PER_DAY,
  SNAP_MINUTES,
  minuteFromOffsetY,
} from './time-grid-layout.ts';

/** Finds the time column element and date under a viewport point, unless occluded. */
export function columnAt(
  root: HTMLElement,
  point: Point,
): { element: HTMLElement; date: CalendarDate } | undefined {
  const hits = document.elementsFromPoint(point.x, point.y);
  const top = hits[0];
  if (
    !top ||
    !root.contains(top) ||
    top.closest('[data-testid="undated-panel"], [data-testid="timegrid-sticky"]')
  ) {
    return undefined;
  }
  for (const hit of hits) {
    const col = hit.closest<HTMLElement>('[data-time-column]');
    const date = col?.dataset.timeColumn;
    if (col && date !== undefined && root.contains(col)) {
      return { element: col, date: date as CalendarDate };
    }
  }
  return undefined;
}

/** Finds an all-day cell under a viewport point. */
export function allDayAt(root: HTMLElement, point: Point): CalendarDate | undefined {
  const hits = document.elementsFromPoint(point.x, point.y);
  const top = hits[0];
  if (!top || !root.contains(top) || top.closest('[data-testid="undated-panel"]')) {
    return undefined;
  }
  for (const hit of hits) {
    const cell = hit.closest<HTMLElement>('[data-testid="timegrid-allday"] [data-day]');
    const day = cell?.dataset.day;
    if (day !== undefined && root.contains(cell)) return day as CalendarDate;
  }
  return undefined;
}

/** Raw minute of day at `point.y` inside `column`. */
export function minuteInColumn(column: HTMLElement, y: number): number {
  const rect = column.getBoundingClientRect();
  return minuteFromOffsetY(y - rect.top, rect.height);
}

/** Grip end (`start` or `end`) on an all-day bar, if the pointer is on one. */
export function barGripAt(bar: HTMLElement, point: Point): BarGrip | undefined {
  for (const grip of bar.querySelectorAll<HTMLElement>('[data-grip]')) {
    const box = grip.getBoundingClientRect();
    if (point.x >= box.left && point.x <= box.right) {
      return grip.dataset.grip === 'start' ? 'start' : 'end';
    }
  }
  return undefined;
}

/** Snapped 1-hour slot bounds at `point.y` inside a time column (for undated/all-day drops). */
export function defaultSlotAt(
  column: HTMLElement,
  y: number,
): { startMin: number; endMin: number } {
  const raw = minuteInColumn(column, y);
  const startMin = Math.max(
    0,
    Math.min(
      MINUTES_PER_DAY - DEFAULT_DURATION_MINUTES,
      Math.floor(raw / SNAP_MINUTES) * SNAP_MINUTES,
    ),
  );
  return { startMin, endMin: Math.min(MINUTES_PER_DAY, startMin + DEFAULT_DURATION_MINUTES) };
}
