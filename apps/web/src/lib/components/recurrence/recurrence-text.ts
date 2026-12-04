/**
 * Natural Korean/English recurrence summary labels:
 * e.g. "매주 월요일", "매월 말일", "2주마다", "Every Monday", "Monthly on the last day".
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import type { CalendarDate } from '$lib/logic/dates.ts';
import { keepsMonthEnd } from '$lib/logic/recurrence-dates.ts';
import {
  modeOf,
  type Recurrence,
  type RecurrenceUnit,
  type RecurrenceWeekday,
} from '$lib/logic/recurrence.ts';

const ONCE: Record<RecurrenceUnit, () => string> = {
  day: () => m.property_date_repeat_daily(),
  week: () => m.property_date_repeat_weekly(),
  month: () => m.property_date_repeat_monthly(),
  year: () => m.property_date_repeat_yearly(),
};

const EVERY: Record<RecurrenceUnit, (inputs: { count: number }) => string> = {
  day: (inputs) => m.card_repeats_every_day(inputs),
  week: (inputs) => m.card_repeats_every_week(inputs),
  month: (inputs) => m.card_repeats_every_month(inputs),
  year: (inputs) => m.card_repeats_every_year(inputs),
};

export const WEEKDAY_SHORT: Record<RecurrenceWeekday, () => string> = {
  mon: () => m.property_date_repeat_weekday_mon_short(),
  tue: () => m.property_date_repeat_weekday_tue_short(),
  wed: () => m.property_date_repeat_weekday_wed_short(),
  thu: () => m.property_date_repeat_weekday_thu_short(),
  fri: () => m.property_date_repeat_weekday_fri_short(),
  sat: () => m.property_date_repeat_weekday_sat_short(),
  sun: () => m.property_date_repeat_weekday_sun_short(),
};

export const WEEKDAY_LONG: Record<RecurrenceWeekday, () => string> = {
  mon: () => m.property_date_repeat_weekday_mon_long(),
  tue: () => m.property_date_repeat_weekday_tue_long(),
  wed: () => m.property_date_repeat_weekday_wed_long(),
  thu: () => m.property_date_repeat_weekday_thu_long(),
  fri: () => m.property_date_repeat_weekday_fri_long(),
  sat: () => m.property_date_repeat_weekday_sat_long(),
  sun: () => m.property_date_repeat_weekday_sun_long(),
};

function cadenceText(recurrence: Recurrence, dueDate?: CalendarDate): string {
  const days = recurrence.unit === 'week' ? recurrence.byWeekday : undefined;
  if (days && days.length > 0) {
    if (recurrence.every === 1 && days.length === 1 && days[0]) {
      return m.card_repeats_weekly_day({ day: WEEKDAY_LONG[days[0]]() });
    }
    const list = days.map((day) => WEEKDAY_SHORT[day]()).join(', ');
    return recurrence.every === 1
      ? m.card_repeats_weekly_days({ days: list })
      : m.card_repeats_every_week_days({ count: recurrence.every, days: list });
  }
  // A chain counted from the day it is done keeps no day of the month.
  const refDate = recurrence.anchor === 'done' ? undefined : (recurrence.from ?? dueDate);
  if (recurrence.unit === 'month' && refDate && keepsMonthEnd(refDate)) {
    return recurrence.every === 1
      ? m.card_repeats_monthly_last_day()
      : m.card_repeats_every_month_last_day({ count: recurrence.every });
  }
  return recurrence.every === 1
    ? ONCE[recurrence.unit]()
    : EVERY[recurrence.unit]({ count: recurrence.every });
}

export function recurrenceText(recurrence: Recurrence, dueDate?: CalendarDate): string {
  let text = cadenceText(recurrence, dueDate);
  if (recurrence.anchor === 'done') text = m.card_repeats_from_done({ how: text });
  if (recurrence.until) text = m.card_repeats_until({ how: text, date: recurrence.until });
  if (modeOf(recurrence) === 'advance_due') text = m.card_repeats_advance_due({ how: text });
  return text;
}

/** The name of a unit in the field that picks it. */
export const UNIT_NAMES: Record<RecurrenceUnit, () => string> = {
  day: () => m.property_date_repeat_unit_day(),
  week: () => m.property_date_repeat_unit_week(),
  month: () => m.property_date_repeat_unit_month(),
  year: () => m.property_date_repeat_unit_year(),
};
