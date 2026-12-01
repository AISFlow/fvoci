/**
 * State and focus restoration for opening the Gantt "Change date" day picker
 * beside a card's row and keeping the chosen day in sight.
 */
import { tick } from 'svelte';

import type { CalendarDate } from '$lib/logic/dates.ts';
import { xOfDay, type Axis } from '$lib/logic/gantt.ts';

export interface GanttDateChangeSource {
  scroller: () => HTMLElement | undefined;
  axis: () => Axis;
  rem: () => number;
  daysRoom: () => number;
  showDay: (date: CalendarDate) => void;
  closeUndated: () => void;
  undatedButton: () => HTMLElement | null | undefined;
}

export class GanttDateChange {
  readonly #source: GanttDateChangeSource;

  cardId = $state<string | undefined>(undefined);
  open = $state(false);
  row = $state<HTMLElement | null>(null);
  /** The card last named to the picker: the picker forgets it as it closes. Not reactive. */
  #changed: string | undefined;

  constructor(source: GanttDateChangeSource) {
    this.#source = source;
  }

  /** "Change date" in a card's "…": the picker opens by the card's row. */
  readonly change = async (cardId: string): Promise<void> => {
    this.row =
      this.#source.scroller()?.querySelector<HTMLElement>(`[data-row="${CSS.escape(cardId)}"]`) ??
      null;
    this.#source.closeUndated();
    this.cardId = cardId;
    this.#changed = cardId;
    await tick();
    this.open = true;
  };

  /** The picker has closed: the focus goes back to the card's bar, or to "No date". */
  readonly closed = async (): Promise<void> => {
    await tick();
    const cardId = this.#changed;
    const row = cardId
      ? this.#source.scroller()?.querySelector<HTMLElement>(`[data-row="${CSS.escape(cardId)}"]`)
      : null;
    this.row = null;
    const back = row?.querySelector<HTMLElement>('[data-bar]');
    if (back) back.focus();
    else this.#source.undatedButton()?.focus();
  };

  /** The board kept a move to `date`: the day comes into sight, if it is not. */
  readonly moved = (date: CalendarDate): void => {
    const scroller = this.#source.scroller();
    if (!scroller) return;
    const axis = this.#source.axis();
    const x = (xOfDay(axis, date) + axis.dayWidth / 2) * this.#source.rem() - scroller.scrollLeft;
    if (x < 0 || x > this.#source.daysRoom()) this.#source.showDay(date);
  };
}
