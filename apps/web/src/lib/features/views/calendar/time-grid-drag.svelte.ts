/**
 * Pointer drag controller for the calendar time grid:
 * - dragging a timed block (first or continuation segment) across days and
 *   times (15-min snap, preserving grab offset and full duration preview) or up
 *   onto the all-day strip (`withoutTime(movedValue(...))`),
 * - dragging a timed block's bottom handle to resize duration (15-min snap, min 15 min),
 * - dragging across an empty day column to create a new timed card (`from`~`to`, 15-min snap),
 * - dragging an undated card from the undated panel onto a time slot or all-day cell,
 * - dragging an all-day bar across all-day cells or down onto a time slot.
 *
 * Uses `$lib/drag/pointer-drag.ts` (`immediate: true`, `escapeCancels: true`) so
 * a mouse click without dragging passes through untouched (opening a card or
 * creating a default-duration slot), while touch waits for long-press so vertical
 * swipes scroll the 00:00–24:00 grid cleanly.
 */
import {
  pointerDrag,
  type PointerDragHandle,
  type PointerDragSession,
} from '$lib/drag/pointer-drag.ts';
import { draggedDays, type BarGrip } from '$lib/logic/calendar.ts';
import { daysBetween, type CalendarDate, type DateValue } from '$lib/logic/dates.ts';
import type { Days } from '$lib/logic/dependencies.ts';
import type { Point } from '$lib/logic/drop-target.ts';

import { allDayAt, barGripAt, columnAt, defaultSlotAt, minuteInColumn } from './time-grid-hit.ts';
import {
  MIN_DURATION_MINUTES,
  MINUTES_PER_DAY,
  SNAP_MINUTES,
  projectMovedBlock,
  slotRangeFromDrag,
  snapMinute,
  type MovedBlockProjection,
  type TimedBlock,
} from './time-grid-layout.ts';

export type TimeGridPreview =
  | { kind: 'move' | 'resize'; id: string; date: CalendarDate; startMin: number; endMin: number }
  | { kind: 'create'; id?: undefined; date: CalendarDate; startMin: number; endMin: number };

export interface AllDayPreview {
  id: string;
  grip: BarGrip;
  days: Days;
}

export interface TimeGridDragSource {
  enabled: () => boolean;
  templateId: () => string | undefined;
  timeZone: () => string;
  block: (cardId: string, date: CalendarDate) => TimedBlock | undefined;
  days: (cardId: string) => Days | undefined;
  onMoveTime: (cardId: string, date: CalendarDate, startMin: number, templateId: string) => void;
  onResizeTime: (cardId: string, date: CalendarDate, endMin: number, templateId: string) => void;
  onConvertToAllDay: (cardId: string, day: CalendarDate, templateId: string) => void;
  onCreateRange: (date: CalendarDate, value: DateValue, templateId: string) => void;
  onDropAllDay: (cardId: string, grip: BarGrip, days: Days, templateId: string) => void;
}

export class TimeGridDrag {
  readonly #source: TimeGridDragSource;
  preview = $state.raw<TimeGridPreview | undefined>(undefined);
  allDayPreview = $state.raw<AllDayPreview | undefined>(undefined);
  /** True while any time-grid drag is in motion (fades the undated drawer out of the way). */
  active = $state(false);
  #root: HTMLElement | undefined;
  #handle: PointerDragHandle | undefined;

  constructor(source: TimeGridDragSource) {
    this.#source = source;
  }

  readonly attach = (root: HTMLElement): (() => void) => {
    this.#root = root;
    const handle = pointerDrag(root, this.#press, { immediate: true, escapeCancels: true });
    this.#handle = handle;
    return () => {
      handle.destroy();
      this.#handle = undefined;
      this.#root = undefined;
    };
  };

  /** Cancels any active drag (for example, when the view's date property changes mid-drag). */
  cancel(): void {
    this.#handle?.cancel();
    this.#clear();
  }

  #clear(): void {
    this.preview = undefined;
    this.allDayPreview = undefined;
    this.active = false;
  }

  #stillValid(pinnedTemplateId: string): boolean {
    return this.#source.enabled() && this.#source.templateId() === pinnedTemplateId;
  }

  #previewDefaultSlot(id: string, date: CalendarDate, column: HTMLElement, y: number): void {
    const slot = defaultSlotAt(column, y);
    this.allDayPreview = undefined;
    this.preview = { kind: 'move', id, date, startMin: slot.startMin, endMin: slot.endMin };
  }

  readonly #press = (event: PointerEvent): PointerDragSession | undefined => {
    const root = this.#root;
    const pinnedTemplateId = this.#source.templateId();
    if (!root || !pinnedTemplateId || !this.#source.enabled()) return undefined;
    const target = event.target instanceof Element ? event.target : null;
    if (!target || target.closest('[data-card-menu], [data-new-card], [data-more]')) {
      return undefined;
    }

    const showAtOnce = event.pointerType !== 'mouse';

    const resizeEl = target.closest<HTMLElement>('[data-time-resize]');
    if (resizeEl?.dataset.timeResize) {
      return this.#resizeSession(root, resizeEl, pinnedTemplateId, showAtOnce);
    }

    const blockEl = target.closest<HTMLElement>('[data-time-block]');
    if (blockEl?.dataset.timeBlock) {
      return this.#moveBlockSession(root, blockEl, pinnedTemplateId, showAtOnce);
    }

    const undatedLine = target.closest<HTMLElement>('[data-testid="undated-list"] [data-card]');
    if (undatedLine?.dataset.card) {
      return this.#undatedSession(root, undatedLine.dataset.card, pinnedTemplateId, showAtOnce);
    }

    const allDayBar = target.closest<HTMLElement>('[data-testid="timegrid-allday"] [data-bar]');
    if (allDayBar?.dataset.bar) {
      const point = { x: event.clientX, y: event.clientY };
      return this.#allDaySession(
        root,
        allDayBar.dataset.bar,
        barGripAt(allDayBar, point) ?? 'move',
        pinnedTemplateId,
        showAtOnce,
      );
    }

    const column = target.closest<HTMLElement>('[data-time-column]');
    if (column?.dataset.timeColumn && !target.closest('a, button')) {
      return this.#createSlotSession(
        column,
        column.dataset.timeColumn as CalendarDate,
        pinnedTemplateId,
        showAtOnce,
      );
    }

    return undefined;
  };

  #resizeSession(
    root: HTMLElement,
    handle: HTMLElement,
    pinnedTemplateId: string,
    showAtOnce: boolean,
  ): PointerDragSession | undefined {
    const id = handle.dataset.timeResize;
    const col = handle.closest<HTMLElement>('[data-time-column]');
    const date = col?.dataset.timeColumn as CalendarDate | undefined;
    if (!id || !col || !date) return undefined;
    const initial = this.#source.block(id, date);
    if (!initial) return undefined;

    const update = (point: Point): void => {
      if (!this.#stillValid(pinnedTemplateId)) {
        this.#clear();
        return;
      }
      this.active = true;
      const activeCol = root.querySelector<HTMLElement>(`[data-time-column="${date}"]`) ?? col;
      const snapped = snapMinute(minuteInColumn(activeCol, point.y), SNAP_MINUTES);
      const minEndMin = initial.continuesBefore ? 0 : initial.startMin + MIN_DURATION_MINUTES;
      const endMin = Math.min(MINUTES_PER_DAY, Math.max(minEndMin, snapped));
      const prev = this.preview;
      if (prev?.kind === 'resize' && prev.id === id && prev.endMin === endMin) return;
      this.preview = { kind: 'resize', id, date, startMin: initial.startMin, endMin };
    };

    return {
      start: (point) => {
        if (showAtOnce) update(point);
      },
      move: update,
      drop: (point) => {
        if (!this.#stillValid(pinnedTemplateId)) {
          this.#clear();
          return;
        }
        update(point);
        const shown = this.preview;
        this.#clear();
        if (shown?.kind !== 'resize') return;
        if (shown.endMin === initial.endMin && initial.hasExplicitEnd) return;
        this.#source.onResizeTime(id, date, shown.endMin, pinnedTemplateId);
      },
      cancel: () => {
        this.#clear();
      },
    };
  }

  #setMovePreview(id: string, next: MovedBlockProjection): void {
    const prev = this.preview;
    if (
      prev?.kind === 'move' &&
      prev.id === id &&
      prev.date === next.previewDate &&
      prev.startMin === next.previewStartMin &&
      prev.endMin === next.previewEndMin
    ) {
      return;
    }
    this.preview = {
      kind: 'move',
      id,
      date: next.previewDate,
      startMin: next.previewStartMin,
      endMin: next.previewEndMin,
    };
  }

  #moveBlockSession(
    root: HTMLElement,
    blockEl: HTMLElement,
    pinnedTemplateId: string,
    showAtOnce: boolean,
  ): PointerDragSession | undefined {
    const id = blockEl.dataset.timeBlock;
    const originCol = blockEl.closest<HTMLElement>('[data-time-column]');
    const originDate = originCol?.dataset.timeColumn as CalendarDate | undefined;
    if (!id || !originCol || !originDate) return undefined;
    const initial = this.#source.block(id, originDate);
    if (!initial) return undefined;
    const initialDays = this.#source.days(id);

    let originPointerMin = initial.startMin;
    let projected: MovedBlockProjection | undefined;

    const update = (point: Point): void => {
      if (!this.#stillValid(pinnedTemplateId)) {
        projected = undefined;
        this.#clear();
        return;
      }
      this.active = true;
      const hit = columnAt(root, point);
      if (hit) {
        this.allDayPreview = undefined;
        projected = projectMovedBlock(
          initial,
          originPointerMin,
          hit.date,
          minuteInColumn(hit.element, point.y),
          this.#source.timeZone(),
          SNAP_MINUTES,
        );
        this.#setMovePreview(id, projected);
        return;
      }
      projected = undefined;
      this.preview = undefined;
      const day = allDayAt(root, point);
      const days = day
        ? initialDays
          ? draggedDays(initialDays, 'move', daysBetween(originDate, day))
          : { first: day, last: day }
        : undefined;
      this.allDayPreview = days ? { id, grip: 'move', days } : undefined;
    };

    return {
      start: (point) => {
        originPointerMin = minuteInColumn(originCol, point.y);
        if (showAtOnce) update(point);
      },
      move: update,
      drop: (point) => {
        if (!this.#stillValid(pinnedTemplateId)) {
          projected = undefined;
          this.#clear();
          return;
        }
        update(point);
        const committed = projected;
        const allDay = this.allDayPreview;
        projected = undefined;
        this.#clear();
        if (committed && !committed.unchanged) {
          this.#source.onMoveTime(
            id,
            committed.targetDate,
            committed.targetStartMin,
            pinnedTemplateId,
          );
        } else if (!committed && allDay) {
          this.#source.onConvertToAllDay(id, allDay.days.first, pinnedTemplateId);
        }
      },
      cancel: () => {
        projected = undefined;
        this.#clear();
      },
    };
  }

  #createSlotSession(
    column: HTMLElement,
    date: CalendarDate,
    pinnedTemplateId: string,
    showAtOnce: boolean,
  ): PointerDragSession {
    let anchorMin = 0;

    const update = (point: Point): void => {
      if (!this.#stillValid(pinnedTemplateId)) {
        this.#clear();
        return;
      }
      this.active = true;
      const range = slotRangeFromDrag(
        date,
        anchorMin,
        minuteInColumn(column, point.y),
        this.#source.timeZone(),
        SNAP_MINUTES,
      );
      const prev = this.preview;
      if (
        prev?.kind === 'create' &&
        prev.date === date &&
        prev.startMin === range.startMin &&
        prev.endMin === range.endMin
      ) {
        return;
      }
      this.preview = { kind: 'create', date, startMin: range.startMin, endMin: range.endMin };
    };

    return {
      start: (point) => {
        anchorMin = minuteInColumn(column, point.y);
        if (showAtOnce) update(point);
      },
      move: update,
      drop: (point) => {
        if (!this.#stillValid(pinnedTemplateId)) {
          this.#clear();
          return;
        }
        const range = slotRangeFromDrag(
          date,
          anchorMin,
          minuteInColumn(column, point.y),
          this.#source.timeZone(),
          SNAP_MINUTES,
        );
        this.#clear();
        this.#source.onCreateRange(date, range.value, pinnedTemplateId);
      },
      cancel: () => {
        this.#clear();
      },
    };
  }

  #undatedSession(
    root: HTMLElement,
    id: string,
    pinnedTemplateId: string,
    showAtOnce: boolean,
  ): PointerDragSession {
    const update = (point: Point): void => {
      if (!this.#stillValid(pinnedTemplateId)) {
        this.#clear();
        return;
      }
      this.active = true;
      const hit = columnAt(root, point);
      if (hit) {
        this.#previewDefaultSlot(id, hit.date, hit.element, point.y);
        return;
      }
      const day = allDayAt(root, point);
      this.preview = undefined;
      this.allDayPreview = day ? { id, grip: 'move', days: { first: day, last: day } } : undefined;
    };

    return {
      start: (point) => {
        if (showAtOnce) update(point);
      },
      move: update,
      drop: (point) => {
        if (!this.#stillValid(pinnedTemplateId)) {
          this.#clear();
          return;
        }
        update(point);
        const timed = this.preview;
        const allDay = this.allDayPreview;
        this.#clear();
        if (timed?.kind === 'move') {
          this.#source.onMoveTime(id, timed.date, timed.startMin, pinnedTemplateId);
        } else if (allDay) {
          this.#source.onDropAllDay(id, 'move', allDay.days, pinnedTemplateId);
        }
      },
      cancel: () => {
        this.#clear();
      },
    };
  }

  #allDaySession(
    root: HTMLElement,
    id: string,
    grip: BarGrip,
    pinnedTemplateId: string,
    showAtOnce: boolean,
  ): PointerDragSession | undefined {
    const initialDays = this.#source.days(id);
    if (!initialDays) return undefined;
    let originDay: CalendarDate | undefined;

    const update = (point: Point): void => {
      if (!this.#stillValid(pinnedTemplateId)) {
        this.#clear();
        return;
      }
      this.active = true;
      const day = allDayAt(root, point);
      if (day && originDay) {
        this.preview = undefined;
        this.allDayPreview = {
          id,
          grip,
          days: draggedDays(initialDays, grip, daysBetween(originDay, day)),
        };
        return;
      }
      const hit = grip === 'move' ? columnAt(root, point) : undefined;
      if (hit) {
        this.#previewDefaultSlot(id, hit.date, hit.element, point.y);
        return;
      }
      this.preview = undefined;
      this.allDayPreview = undefined;
    };

    return {
      start: (point) => {
        originDay = allDayAt(root, point);
        if (showAtOnce) update(point);
      },
      move: update,
      drop: (point) => {
        if (!this.#stillValid(pinnedTemplateId)) {
          this.#clear();
          return;
        }
        update(point);
        const timed = this.preview;
        const allDay = this.allDayPreview;
        this.#clear();
        if (timed?.kind === 'move') {
          this.#source.onMoveTime(id, timed.date, timed.startMin, pinnedTemplateId);
        } else if (
          allDay &&
          (allDay.days.first !== initialDays.first || allDay.days.last !== initialDays.last)
        ) {
          this.#source.onDropAllDay(id, grip, allDay.days, pinnedTemplateId);
        }
      },
      cancel: () => {
        this.#clear();
      },
    };
  }
}
