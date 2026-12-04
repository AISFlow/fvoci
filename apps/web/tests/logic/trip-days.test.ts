import { describe, expect, it } from 'vitest';

import {
  addDays,
  buildTripDays,
  daysBetween,
  estimateRoute,
  lodgingFor,
  planDayShift,
  stayMinutesOf,
} from '../../src/lib/logic/trip-days.ts';
import {
  dayItems,
  nightsAndDays,
  readiness,
  tripDayDates,
} from '../../src/lib/logic/trip-timeline.ts';

import { booking, stop } from './support/trip-fixtures.ts';

describe('the days of a trip', () => {
  it('numbers the days from the start and sums transit, stay and distance', () => {
    const stops = [
      stop({
        id: 'b',
        dayDate: '2031-05-02',
        sortOrder: 10,
        arriveTime: '09:00',
        departTime: '10:30',
      }),
      stop({
        id: 'c',
        dayDate: '2031-05-02',
        sortOrder: 20,
        arriveTime: '11:00',
        departTime: '12:00',
        transitMinutes: 20,
        distanceKm: 18.4,
      }),
      stop({ id: 'a', dayDate: '2031-05-01', sortOrder: 10, arriveTime: '15:00' }),
    ];
    const days = buildTripDays('2031-05-01', stops, []);
    expect(days.map((day) => [day.dayDate, day.dayNumber])).toEqual([
      ['2031-05-01', 1],
      ['2031-05-02', 2],
    ]);
    expect(stops.map((one) => one.id)).toEqual(['a', 'b', 'c']);
    const second = days[1];
    expect(second?.totalTransitMinutes).toBe(20);
    expect(second?.totalStayMinutes).toBe(150);
    expect(second?.totalDistanceKm).toBe(18.4);
    expect(second?.firstStart).toBe('09:00');
    expect(second?.lastEnd).toBe('12:00');
    expect(second?.multiStopMapsUrl).toContain('https://www.google.com/maps/dir/?api=1');
  });

  it('finds the minutes a leg is short of and the ripple that clears it', () => {
    const day = [
      stop({
        id: 's1',
        dayDate: '2031-05-03',
        sortOrder: 10,
        arriveTime: '09:00',
        departTime: '10:05',
      }),
      stop({
        id: 's2',
        dayDate: '2031-05-03',
        sortOrder: 20,
        arriveTime: '10:20',
        departTime: '11:20',
        transitMinutes: 35,
      }),
      stop({ id: 's3', dayDate: '2031-05-03', sortOrder: 30, arriveTime: '12:00' }),
    ];
    buildTripDays(null, day, []);
    expect(day[1]?.transitConflictMinutes).toBe(20);
    expect(day[2]?.transitConflictMinutes).toBeNull();
    const plan = planDayShift(day, 's2', 30);
    expect(plan).toEqual({
      ok: true,
      updates: [
        { stopId: 's2', arriveTime: '10:50', departTime: '11:50' },
        { stopId: 's3', arriveTime: '12:30', departTime: null },
      ],
    });
  });

  it('refuses a shift past midnight and an unknown stop', () => {
    const day = [
      stop({ id: 'late', dayDate: '2031-05-04', arriveTime: '23:40', title: 'Night market' }),
    ];
    expect(planDayShift(day, 'late', 30)).toEqual({
      ok: false,
      reason: 'crosses_midnight',
      title: 'Night market',
    });
    expect(planDayShift(day, 'missing', 15)).toEqual({ ok: false, reason: 'stop_not_found' });
  });

  it('marks the change of time zone and recommends fuel before a long drive', () => {
    const stops = [
      stop({ id: 'x', dayDate: '2031-06-01', ianaTz: 'Asia/Seoul', arriveTime: '10:00' }),
      stop({ id: 'y', dayDate: '2031-06-02', ianaTz: 'Asia/Bangkok', arriveTime: '10:00' }),
      stop({ id: 'z', dayDate: '2031-06-03', ianaTz: 'Asia/Bangkok', distanceKm: 420 }),
    ];
    const days = buildTripDays('2031-06-01', stops, []);
    expect(days[0]?.timezoneShiftLabel).toBeNull();
    expect(days[1]?.timezoneShiftLabel).toBe('-2h');
    expect(days[2]?.longDriveDay).toBe(true);
    expect(days[1]?.fuelRecommended).toBe(true);
  });

  it('names the lodging of each night', () => {
    const hotel = booking({
      id: 'h',
      bookingKind: 'lodging',
      startAt: '2031-05-01T15:00',
      endAt: '2031-05-03T11:00',
    });
    expect(lodgingFor('2031-05-01', [hotel])).toBe(hotel);
    expect(lodgingFor('2031-05-02', [hotel])).toBe(hotel);
    expect(lodgingFor('2031-05-03', [hotel])).toBeUndefined();
  });

  it('counts days and stays by the calendar alone', () => {
    expect(daysBetween('2031-12-30', '2032-01-02')).toBe(3);
    expect(addDays('2032-02-28', 1)).toBe('2032-02-29');
    expect(stayMinutesOf('10:05', '11:20')).toBe(75);
    expect(stayMinutesOf('11:20', '10:05')).toBeUndefined();
  });

  it('estimates a leg offline by its mode', () => {
    const origin = { lat: 37.5665, lng: 126.978 };
    const destination = { lat: 37.4563, lng: 126.7052 };
    const drive = estimateRoute(origin, destination, 'drive');
    const walk = estimateRoute(origin, destination, 'walk');
    expect(drive.source).toBe('haversine_estimate');
    expect(drive.distanceKm).toBeGreaterThan(30);
    expect(walk.transitMinutes).toBeGreaterThan(drive.transitMinutes);
    expect(estimateRoute(origin, destination, 'none').transitMinutes).toBe(0);
  });
});

describe('the timeline of a day', () => {
  const flight = booking({
    id: 'f',
    bookingKind: 'flight',
    startAt: '2031-05-01T08:30',
    endAt: '2031-05-01T10:45',
    codeOrFlightNo: 'XX123',
  });
  const car = booking({
    id: 'r',
    bookingKind: 'rental_car',
    startAt: '2031-05-01T11:30',
    endAt: '2031-05-03T17:00',
  });
  const hotel = booking({
    id: 'h',
    bookingKind: 'lodging',
    startAt: '2031-05-01',
    endAt: '2031-05-03',
  });
  const bookings = [hotel, car, flight];

  it('weaves flights and the car between the stops by their clocks, the lodging last', () => {
    const stops = [
      stop({ id: 'one', dayDate: '2031-05-01', sortOrder: 10, arriveTime: '11:00' }),
      stop({ id: 'two', dayDate: '2031-05-01', sortOrder: 20, arriveTime: '14:00' }),
    ];
    const kinds = dayItems('2031-05-01', stops, bookings).map((item) =>
      item.kind === 'stop' ? `stop ${String(item.number)}` : item.kind,
    );
    expect(kinds).toEqual(['flight', 'stop 1', 'pickup', 'stop 2', 'lodging']);
  });

  it('puts the checkout first and the car return by its clock', () => {
    const stops = [stop({ id: 'three', dayDate: '2031-05-03', arriveTime: '13:00' })];
    const kinds = dayItems('2031-05-03', stops, bookings).map((item) => item.kind);
    expect(kinds).toEqual(['checkout', 'stop', 'return']);
  });

  it('puts a banner without a clock before the stops', () => {
    const dated = booking({
      id: 'p',
      bookingKind: 'transit_or_pass',
      startAt: '2031-05-02',
      endAt: '2031-05-04',
    });
    const stops = [stop({ id: 'free', dayDate: '2031-05-02' })];
    expect(dayItems('2031-05-02', stops, [dated]).map((item) => item.kind)).toEqual([
      'pass',
      'stop',
    ]);
  });

  it('counts nights, days, the plan dates and readiness', () => {
    expect(nightsAndDays({ startDate: '2031-05-01', endDate: '2031-05-05' }, [])).toEqual({
      nights: 4,
      days: 5,
    });
    expect(
      tripDayDates({ startDate: '2031-05-01', endDate: '2031-05-03' }, [{ dayDate: '2031-05-06' }]),
    ).toEqual(['2031-05-01', '2031-05-02', '2031-05-03', '2031-05-06']);
    expect(
      readiness(
        [{ done: true } as never, { done: false } as never],
        [{ packed: true } as never, { packed: true } as never],
      ),
    ).toBe(75);
  });
});
