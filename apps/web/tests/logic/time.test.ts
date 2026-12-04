import { describe, expect, it } from 'vitest';

import type { CalendarDate } from '$lib/logic/dates.ts';
import {
  durationParts,
  formatDurationInput,
  formatTimerClock,
  fromDateTimeInput,
  groupEntriesByDay,
  liveSummary,
  msInRange,
  parseDurationInput,
  periodBounds,
  shiftPeriod,
  toDateTimeInput,
  wallClockTime,
} from '$lib/logic/time.ts';

describe('time logic: duration formatting', () => {
  it('formats HH:MM:SS and clamps negatives to 00:00:00', () => {
    expect(formatTimerClock(-5000)).toBe('00:00:00');
    expect(formatTimerClock(0)).toBe('00:00:00');
    expect(formatTimerClock(5_999)).toBe('00:00:05');
    expect(formatTimerClock(3_661_000)).toBe('01:01:01');
    expect(formatTimerClock(100 * 3_600_000)).toBe('100:00:00');
  });

  it('splits hours, minutes, and seconds cleanly', () => {
    expect(durationParts(7_385_000)).toEqual({ hours: 2, minutes: 3, seconds: 5 });
  });

  it('parses natural-language English, Korean, colon, and bare-hour durations', () => {
    const MIN = 60_000;
    expect(parseDurationInput('1h 30m')).toBe(90 * MIN);
    expect(parseDurationInput('1h30m')).toBe(90 * MIN);
    expect(parseDurationInput('2 hrs 15 mins')).toBe(135 * MIN);
    expect(parseDurationInput('1시간 30분')).toBe(90 * MIN);
    expect(parseDurationInput('1시간30분')).toBe(90 * MIN);
    expect(parseDurationInput('1시간 반')).toBe(90 * MIN);
    expect(parseDurationInput('반시간')).toBe(30 * MIN);
    expect(parseDurationInput('90분')).toBe(90 * MIN);
    expect(parseDurationInput('45m')).toBe(45 * MIN);
    expect(parseDurationInput('1.5')).toBe(90 * MIN);
    expect(parseDurationInput('0.5')).toBe(30 * MIN);
    expect(parseDurationInput('2')).toBe(120 * MIN);
    expect(parseDurationInput('1:30')).toBe(90 * MIN);
    expect(parseDurationInput('1h 30')).toBe(90 * MIN);
    expect(parseDurationInput('1시간 15')).toBe(75 * MIN);
    expect(parseDurationInput('1분 30초')).toBe(90_000);
    expect(formatDurationInput(90 * MIN)).toBe('1h 30m');
    expect(formatDurationInput(45 * MIN)).toBe('45m');

    expect(parseDurationInput('')).toBeUndefined();
    expect(parseDurationInput('   ')).toBeUndefined();
    expect(parseDurationInput('0')).toBeUndefined();
    expect(parseDurationInput('0m')).toBeUndefined();
    expect(parseDurationInput('-30m')).toBeUndefined();
    expect(parseDurationInput('1h 2h')).toBeUndefined();
    expect(parseDurationInput('1:75')).toBeUndefined();
    expect(parseDurationInput('not a duration')).toBeUndefined();
  });

  it('keeps seconds: what it formats it reads back to the millisecond', () => {
    expect(parseDurationInput('30s')).toBe(30_000);
    expect(parseDurationInput('30초')).toBe(30_000);
    expect(parseDurationInput('1분 30초')).toBe(90_000);
    expect(formatDurationInput(30_000)).toBe('30s');
    expect(formatDurationInput(90_000)).toBe('1m 30s');
    // An hour and more keeps its seconds too, so a chip on a timer's entry shows what it saves.
    const timed = 3_600_000 + 4 * 60_000 + 25_000;
    expect(formatDurationInput(timed)).toBe('1h 4m 25s');
    expect(parseDurationInput(formatDurationInput(timed))).toBe(timed);
  });

  it('takes a day at most, so a bare number meant as minutes is refused, not days long', () => {
    expect(parseDurationInput('24')).toBe(24 * 3_600_000);
    expect(parseDurationInput('24h')).toBe(24 * 3_600_000);
    expect(parseDurationInput('24:00')).toBe(24 * 3_600_000);
    expect(parseDurationInput('45')).toBeUndefined();
    expect(parseDurationInput('90')).toBeUndefined();
    expect(parseDurationInput('24.5')).toBeUndefined();
    expect(parseDurationInput('25h')).toBeUndefined();
    expect(parseDurationInput('10000h')).toBeUndefined();
    expect(parseDurationInput('1441m')).toBeUndefined();
    expect(parseDurationInput('90m')).toBe(90 * 60_000);
    expect(parseDurationInput('90분')).toBe(90 * 60_000);
  });
});

describe('time logic: a time on the wall clock', () => {
  it('is 09:00 on the clocks of a day of 23 or 25 hours', () => {
    const zone = 'America/New_York';
    // 2026-03-08 springs forward at 02:00, 2026-11-01 falls back at 02:00.
    for (const day of ['2026-03-08', '2026-11-01', '2026-06-15'] as const) {
      const at = wallClockTime(day as CalendarDate, 9, 0, zone);
      expect(toDateTimeInput(at, zone)).toBe(`${day}T09:00`);
      expect(at).toBe(fromDateTimeInput(`${day}T09:00`, zone));
    }
    expect(wallClockTime('2026-03-08' as CalendarDate, 9, 0, zone)).toBe(
      Date.UTC(2026, 2, 8, 13, 0),
    );
    expect(wallClockTime('2026-11-01' as CalendarDate, 9, 0, zone)).toBe(
      Date.UTC(2026, 10, 1, 14, 0),
    );
  });

  it('is the same instant whatever zone the machine runs in', () => {
    for (const zone of ['UTC', 'Asia/Seoul', 'Pacific/Kiritimati']) {
      const at = wallClockTime('2026-11-23' as CalendarDate, 9, 0, zone);
      expect(toDateTimeInput(at, zone)).toBe('2026-11-23T09:00');
    }
    expect(wallClockTime('2026-11-23' as CalendarDate, 9, 0, 'Asia/Seoul')).toBe(
      Date.UTC(2026, 10, 23, 0, 0),
    );
    expect(wallClockTime('2026-11-23' as CalendarDate, 9, 0, 'Pacific/Kiritimati')).toBe(
      Date.UTC(2026, 10, 22, 19, 0),
    );
  });
});

describe('time logic: inclusive period boundaries', () => {
  it('computes exact inclusive day bounds [startOfDay, startOfNextDay - 1] in Asia/Seoul', () => {
    const anchor = '2026-11-24' as CalendarDate;
    const bounds = periodBounds(anchor, 'day', 'Asia/Seoul', 1);
    expect(bounds.firstDay).toBe('2026-11-24');
    expect(bounds.lastDay).toBe('2026-11-24');
    // 2026-11-24T00:00:00+09:00 == 2026-11-23T15:00:00Z
    expect(bounds.from).toBe(Date.UTC(2026, 10, 23, 15, 0, 0, 0));
    expect(bounds.to).toBe(Date.UTC(2026, 10, 24, 15, 0, 0, 0) - 1);
  });

  it('respects DST 23-hour spring-forward and 25-hour fall-back days', () => {
    // America/New_York spring forward: 2026-03-08 (23h)
    const spring = periodBounds('2026-03-08' as CalendarDate, 'day', 'America/New_York', 7);
    expect(spring.to - spring.from + 1).toBe(23 * 3_600_000);

    // America/New_York fall back: 2026-11-01 (25h)
    const fall = periodBounds('2026-11-01' as CalendarDate, 'day', 'America/New_York', 7);
    expect(fall.to - fall.from + 1).toBe(25 * 3_600_000);
  });

  it('computes week bounds for Monday and Sunday week starts', () => {
    // 2026-11-24 is Tuesday
    const mon = periodBounds('2026-11-24' as CalendarDate, 'week', 'UTC', 1);
    expect(mon.firstDay).toBe('2026-11-23');
    expect(mon.lastDay).toBe('2026-11-29');
    expect(mon.from).toBe(Date.UTC(2026, 10, 23, 0, 0, 0, 0));
    expect(mon.to).toBe(Date.UTC(2026, 10, 30, 0, 0, 0, 0) - 1);

    const sun = periodBounds('2026-11-24' as CalendarDate, 'week', 'UTC', 7);
    expect(sun.firstDay).toBe('2026-11-22');
    expect(sun.lastDay).toBe('2026-11-28');
  });

  it('computes inclusive month bounds across leap and non-leap Februaries', () => {
    const leap = periodBounds('2024-02-15' as CalendarDate, 'month', 'UTC', 1);
    expect(leap.firstDay).toBe('2024-02-01');
    expect(leap.lastDay).toBe('2024-02-29');
    expect(leap.to).toBe(Date.UTC(2024, 2, 1, 0, 0, 0, 0) - 1);

    const nonLeap = periodBounds('2026-02-15' as CalendarDate, 'month', 'UTC', 1);
    expect(nonLeap.lastDay).toBe('2026-02-28');
  });

  it('shifts day, week, and month anchors clamping month ends', () => {
    expect(shiftPeriod('2026-01-31' as CalendarDate, 'month', 1)).toBe('2026-02-28');
    expect(shiftPeriod('2024-01-31' as CalendarDate, 'month', 1)).toBe('2024-02-29');
    expect(shiftPeriod('2026-03-01' as CalendarDate, 'day', -1)).toBe('2026-02-28');
    expect(shiftPeriod('2026-11-24' as CalendarDate, 'week', 1)).toBe('2026-12-01');
  });
});

describe('time logic: date-time input conversion and live summary', () => {
  it('round-trips datetime-local strings in an explicit IANA timezone', () => {
    const instant = Date.UTC(2026, 10, 24, 1, 30, 0); // 10:30 in Asia/Seoul
    const formatted = toDateTimeInput(instant, 'Asia/Seoul');
    expect(formatted).toBe('2026-11-24T10:30');
    expect(fromDateTimeInput(formatted, 'Asia/Seoul')).toBe(instant);
    expect(fromDateTimeInput('2026-02-30T10:00', 'UTC')).toBeUndefined();
    expect(fromDateTimeInput('not-a-date', 'UTC')).toBeUndefined();
  });

  it('adds live active elapsed ms to summary only when inside range and filter', () => {
    const base = {
      totalMs: 600_000,
      byKind: { lecture: 600_000, study: 0, work: 0, other: 0 },
      count: 2,
    };
    const active = { kind: 'study' as const, startedAt: 1_000_000, endedAt: null };
    const range = { from: 900_000, to: 2_000_000 };

    const updated = liveSummary(base, active, 1_050_000, range, 'all');
    expect(updated.totalMs).toBe(650_000);
    expect(updated.byKind.study).toBe(50_000);
    expect(updated.count).toBe(2);

    // Filtered out by kind
    expect(liveSummary(base, active, 1_050_000, range, 'lecture')).toEqual(base);

    // Outside period range
    expect(liveSummary(base, active, 1_050_000, { from: 0, to: 500_000 }, 'all')).toEqual(base);
  });

  it('groups entries by local day in the given timezone', () => {
    const entries = [
      { id: '1', startedAt: Date.UTC(2026, 10, 24, 16, 0, 0) }, // 2026-11-25 01:00 KST
      { id: '2', startedAt: Date.UTC(2026, 10, 24, 14, 0, 0) }, // 2026-11-24 23:00 KST
    ];
    const groups = groupEntriesByDay(entries, 'Asia/Seoul');
    expect(groups.map((g) => g.day)).toEqual(['2026-11-25', '2026-11-24']);
  });
});

describe('time logic: a period counts the part of each entry in it', () => {
  const HOUR = 3_600_000;
  const at = (local: string, zone: string): number => {
    const instant = fromDateTimeInput(local, zone);
    if (instant === undefined) throw new Error(`${local} in ${zone}`);
    return instant;
  };
  const day = (date: string, zone: string) => periodBounds(date as CalendarDate, 'day', zone, 1);

  it.each(['UTC', 'Asia/Seoul', 'Pacific/Kiritimati'])(
    'an entry over midnight counts its part in each day in %s',
    (zone) => {
      const entry = {
        startedAt: at('2026-11-24T23:00', zone),
        endedAt: at('2026-11-25T01:30', zone),
      };
      expect(msInRange(entry, entry.endedAt, day('2026-11-24', zone))).toBe(HOUR);
      expect(msInRange(entry, entry.endedAt, day('2026-11-25', zone))).toBe(1.5 * HOUR);
      expect(msInRange(entry, entry.endedAt, day('2026-11-26', zone))).toBe(0);
      const week = periodBounds('2026-11-24' as CalendarDate, 'week', zone, 1);
      expect(msInRange(entry, entry.endedAt, week)).toBe(2.5 * HOUR);
    },
  );

  it.each(['UTC', 'Asia/Seoul', 'Pacific/Kiritimati'])(
    'a running timer adds only its time in the period in %s',
    (zone) => {
      const base = { totalMs: 0, byKind: { lecture: 0, study: 0, work: 0, other: 0 }, count: 1 };
      const active = {
        kind: 'study' as const,
        startedAt: at('2026-11-24T22:00', zone),
        endedAt: null,
      };
      const now = at('2026-11-25T02:00', zone);
      const today = liveSummary(base, active, now, day('2026-11-25', zone));
      expect(today.totalMs).toBe(2 * HOUR);
      expect(today.byKind.study).toBe(2 * HOUR);
      expect(today.count).toBe(1);
      expect(liveSummary(base, active, now, day('2026-11-24', zone)).totalMs).toBe(2 * HOUR);
      expect(liveSummary(base, active, now, day('2026-11-26', zone))).toEqual(base);
      expect(liveSummary(base, active, now, day('2026-11-23', zone))).toEqual(base);
    },
  );

  it.each(['UTC', 'Asia/Seoul', 'Pacific/Kiritimati'])(
    'an entry that ran into the period is grouped under its first day in %s',
    (zone) => {
      const bounds = day('2026-11-25', zone);
      const entries = [
        { id: 'late', startedAt: at('2026-11-25T09:00', zone) },
        { id: 'over midnight', startedAt: at('2026-11-24T23:00', zone) },
      ];
      const groups = groupEntriesByDay(entries, zone, bounds.from);
      expect(groups.map((group) => [group.day, group.entries.length])).toEqual([['2026-11-25', 2]]);
      expect(groupEntriesByDay(entries, zone).map((group) => group.day)).toEqual([
        '2026-11-25',
        '2026-11-24',
      ]);
    },
  );
});
