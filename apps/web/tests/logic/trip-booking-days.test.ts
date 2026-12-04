/**
 * The days of a plan that only a booking puts on it: a flight, the pick-up and
 * the return of a rental car, the check-in and the checkout of a lodging, on a
 * date no stop is on yet, are days of the plan too (the pills, the day
 * timeline, the print sheet), and are numbered from the trip's first day, not
 * from its first stop. Dates are text, never read through `Date`. Every name
 * and place is made up.
 */
import { describe, expect, it } from 'vitest';

import {
  bookingDays,
  dayItems,
  dayNumbering,
  tripDayDates,
} from '../../src/lib/logic/trip-timeline.ts';

import { booking, stop } from './support/trip-fixtures.ts';

const flight = booking({
  id: 'f',
  bookingKind: 'flight',
  startAt: '2031-05-01T08:30',
  endAt: '2031-05-02T06:10',
});
const car = booking({
  id: 'c',
  bookingKind: 'rental_car',
  startAt: '2031-05-02T10:00',
  endAt: '2031-05-04T18:00',
});
const lodging = booking({
  id: 'l',
  bookingKind: 'lodging',
  startAt: '2031-05-02',
  endAt: '2031-05-04',
});
const NONE = { startDate: null, endDate: null };

describe('the days a booking puts on the plan', () => {
  it('lists the dates of flights, rentals and lodgings of a trip with no stops or dates', () => {
    expect(tripDayDates(NONE, [], [flight, car, lodging])).toEqual([
      '2031-05-01',
      '2031-05-02',
      '2031-05-04',
    ]);
  });

  it('lists them past a start date alone, and past the end of the dates the trip has', () => {
    expect(tripDayDates({ startDate: '2031-05-01', endDate: null }, [], [car])).toEqual([
      '2031-05-01',
      '2031-05-02',
      '2031-05-04',
    ]);
    expect(tripDayDates({ startDate: '2031-05-01', endDate: '2031-05-02' }, [], [lodging])).toEqual(
      ['2031-05-01', '2031-05-02', '2031-05-04'],
    );
  });

  it('lists a day once, whoever puts it there, in order', () => {
    const stops = [
      stop({ id: 'a', dayDate: '2031-05-04' }),
      stop({ id: 'b', dayDate: '2031-05-03' }),
    ];
    expect(tripDayDates(NONE, stops, [lodging, car, flight])).toEqual([
      '2031-05-01',
      '2031-05-02',
      '2031-05-03',
      '2031-05-04',
    ]);
  });

  it('leaves out what a booking has no date or no banner for', () => {
    const undated = booking({ id: 'u', bookingKind: 'flight', startAt: 'soon', endAt: '' });
    const unknown = booking({
      id: 'k',
      bookingKind: 'car_ferry' as never,
      startAt: '2031-06-01',
      endAt: '2031-06-02',
    });
    expect(tripDayDates(NONE, [], [undated, unknown])).toEqual([]);
  });

  it('puts a banner on every day it adds', () => {
    const days = tripDayDates(NONE, [], [flight, car, lodging]);
    for (const day of days) {
      expect(dayItems(day, [], [flight, car, lodging]).length).toBeGreaterThan(0);
    }
  });

  it('numbers them from the first day, whichever of stops and bookings comes first', () => {
    const stops = [stop({ id: 'a', dayDate: '2031-05-03' })];
    const bookings = [flight, car];
    const numberOf = dayNumbering(NONE, stops, bookings);
    expect(['2031-05-01', '2031-05-02', '2031-05-03', '2031-05-04'].map(numberOf)).toEqual([
      1, 2, 3, 4,
    ]);
    expect(dayNumbering(NONE, [], bookings)('2031-05-04')).toBe(4);
    // A start date is still the first day.
    expect(dayNumbering({ startDate: '2031-04-30' }, stops, bookings)('2031-05-01')).toBe(2);
  });

  it('keeps a start date as the first day, a booking before it Day 0 as a stop there is', () => {
    const night = booking({
      id: 'n',
      bookingKind: 'flight',
      startAt: '2031-04-30T23:30',
      endAt: '2031-05-01T06:00',
    });
    const before = stop({ id: 's', dayDate: '2031-04-30' });
    expect(tripDayDates({ startDate: '2031-05-01', endDate: null }, [], [night])).toEqual([
      '2031-04-30',
      '2031-05-01',
    ]);
    const numberOf = dayNumbering({ startDate: '2031-05-01' }, [before], [night]);
    expect([numberOf('2031-04-30'), numberOf('2031-05-01')]).toEqual([0, 1]);
    // With no start date the first day of the plan is, whichever it is.
    expect(
      dayNumbering(NONE, [stop({ id: 't', dayDate: '2031-05-01' })], [night])('2031-04-30'),
    ).toBe(1);
  });
});

describe('a lodging whose dates make no night', () => {
  const sameDay = booking({
    id: 'same',
    bookingKind: 'lodging',
    startAt: '2031-05-02',
    endAt: '2031-05-02',
  });
  const backwards = booking({
    id: 'back',
    bookingKind: 'lodging',
    startAt: '2031-05-04',
    endAt: '2031-05-02',
  });

  it('puts no day on the plan when it is checked in and out on one date: nothing is on it', () => {
    expect(bookingDays(sameDay)).toEqual([]);
    expect(tripDayDates(NONE, [], [sameDay])).toEqual([]);
    expect(dayItems('2031-05-02', [], [sameDay])).toEqual([]);
  });

  it('puts only its checkout on the plan when the dates are the wrong way round', () => {
    expect(bookingDays(backwards)).toEqual(['2031-05-02']);
    expect(dayItems('2031-05-02', [], [backwards]).map((item) => item.kind)).toEqual(['checkout']);
    // The date it would have been checked in on has no night of it to show.
    expect(dayItems('2031-05-04', [], [backwards])).toEqual([]);
  });

  it('does not take the first day of the numbering from a day that has nothing on it', () => {
    const stops = [stop({ id: 'a', dayDate: '2031-05-03' })];
    expect(dayNumbering(NONE, stops, [sameDay])('2031-05-03')).toBe(1);
  });

  it('puts a banner on every day any booking of any kind adds, whatever its dates', () => {
    const dates = ['2031-05-01', '2031-05-02', '2031-05-03', 'soon', ''];
    const kinds = ['flight', 'rental_car', 'transit_or_pass', 'lodging'] as const;
    for (const bookingKind of kinds) {
      for (const startAt of dates) {
        for (const endAt of dates) {
          const one = booking({ id: 'x', bookingKind, startAt, endAt });
          for (const day of bookingDays(one)) {
            expect(
              dayItems(day, [], [one]).length,
              `${bookingKind} ${startAt}..${endAt} on ${day}`,
            ).toBeGreaterThan(0);
          }
        }
      }
    }
  });

  it('is still checked in on the day it names where it names no checkout', () => {
    const open = booking({ id: 'o', bookingKind: 'lodging', startAt: '2031-05-02', endAt: '' });
    expect(bookingDays(open)).toEqual(['2031-05-02']);
  });
});
