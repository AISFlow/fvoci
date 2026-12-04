/**
 * Wall-clock hour and minute label formatters for the time grid axis and drag
 * previews. Formats against UTC (`Date.UTC`) so results never depend on the
 * device's local time zone.
 */
import type { HourCycle } from '$lib/logic/format.ts';

const MINUTES_PER_DAY = 24 * 60;
const formatters = new Map<string, Intl.DateTimeFormat>();

/** Formats an hour-axis tick (`0`..`23`) in `locale` and `hourCycle`. */
export function formatHourLabel(hour: number, locale: string, hourCycle: HourCycle): string {
  const key = `${locale}\u0000${hourCycle}`;
  let formatter = formatters.get(key);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat(locale, {
      timeZone: 'UTC',
      hourCycle,
      hour: hourCycle === 'h23' ? '2-digit' : 'numeric',
      ...(hourCycle === 'h23' ? { minute: '2-digit' } : {}),
    });
    formatters.set(key, formatter);
  }
  return formatter.format(Date.UTC(2000, 0, 1, hour, 0));
}

/** Formats a minute-of-day (`0`..`1440`) as wall-clock text for previews and labels. */
export function formatMinuteLabel(
  minuteOfDay: number,
  locale: string,
  hourCycle: HourCycle,
): string {
  const clamped = Math.max(0, Math.min(MINUTES_PER_DAY, Math.round(minuteOfDay)));
  if (clamped === MINUTES_PER_DAY && hourCycle === 'h23') return '24:00';
  const hour = Math.floor((clamped % MINUTES_PER_DAY) / 60);
  const minute = clamped % 60;
  const key = `${locale}\u0000${hourCycle}\u0000hm`;
  let formatter = formatters.get(key);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat(locale, {
      timeZone: 'UTC',
      hourCycle,
      hour: hourCycle === 'h23' ? '2-digit' : 'numeric',
      minute: '2-digit',
    });
    formatters.set(key, formatter);
  }
  return formatter.format(Date.UTC(2000, 0, 1, hour, minute));
}
