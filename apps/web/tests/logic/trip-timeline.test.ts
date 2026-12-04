/**
 * A day of a trip as it is shown: an unknown booking kind puts nothing on it
 * (rather than taking the page down), a rental car's banners point at their
 * own ends, a measured route is dropped once its leg has changed, and stops
 * swap in the order they are shown. Every name and place is made up.
 */
import { describe, expect, it } from 'vitest';

import {
  bannerPlace,
  dayItems,
  dayNumbering,
  legUnchanged,
  staleLegs,
  swapped,
  type AskedLeg,
} from '../../src/lib/logic/trip-timeline.ts';
import type { TripBooking, TripStop } from '../../src/lib/logic/trip-wire.ts';

const DAY = '2031-05-01';

function stop(id: string, sortOrder: number, more: Partial<TripStop> = {}): TripStop {
  return {
    id,
    sortOrder,
    dayDate: DAY,
    title: id,
    transitMode: 'drive',
    lat: 33 + sortOrder / 100,
    lng: 126,
    ...more,
  } as TripStop;
}

function booking(more: Partial<TripBooking>): TripBooking {
  return {
    id: 'b1',
    bookingKind: 'rental_car',
    provider: 'Example Cars',
    originOrRegion: '',
    destinationOrAddress: '',
    startAt: `${DAY}T09:00`,
    endAt: `${DAY}T18:00`,
    lat: 33.5,
    lng: 126.5,
    googlePlaceId: 'synthetic-place-return',
    ...more,
  } as TripBooking;
}

describe('the items of a day', () => {
  it('leaves out a booking of a kind it does not know, and shows the rest', () => {
    const items = dayItems(
      DAY,
      [stop('a', 10, { arriveTime: '10:00' })],
      [booking({ bookingKind: 'car_ferry' as TripBooking['bookingKind'] }), booking({ id: 'b2' })],
    );
    expect(items.map((item) => item.kind)).toEqual(['pickup', 'stop', 'return']);
  });
});

describe('where a rental car banner points', () => {
  it('sends a one-way pick-up to its origin by name, and the return to the pinned destination', () => {
    const oneWay = booking({
      originOrRegion: 'Sample Airport desk',
      destinationOrAddress: 'Made-up Harbor desk',
    });
    const pickup = bannerPlace('pickup', oneWay);
    expect(pickup.address).toBe('Sample Airport desk');
    expect(pickup.place).toEqual({ label: 'Sample Airport desk' });
    const back = bannerPlace('return', oneWay);
    expect(back.address).toBe('Made-up Harbor desk');
    expect(back.place).toMatchObject({ lat: 33.5, googlePlaceId: 'synthetic-place-return' });
  });

  it('pins both ends where the car is picked up and returned at one place', () => {
    const roundTrip = booking({ originOrRegion: 'Sample Airport desk' });
    for (const kind of ['pickup', 'return'] as const) {
      expect(bannerPlace(kind, roundTrip)).toMatchObject({
        address: 'Sample Airport desk',
        place: { lat: 33.5, label: 'Sample Airport desk' },
      });
    }
  });
});

describe('a route measured for a leg', () => {
  const before = stop('a', 10);
  const after = stop('b', 20);
  const leg: AskedLeg = {
    stopId: 'b',
    previousId: 'a',
    from: { lat: before.lat ?? 0, lng: 126 },
    to: { lat: after.lat ?? 0, lng: 126 },
    mode: 'drive',
  };

  it('is kept while the two stops, their places and the way are as asked', () => {
    expect(legUnchanged([after, before], leg)).toBe(true);
  });

  it('is dropped once a stop moved, the way changed, or another stop came between', () => {
    expect(legUnchanged([before, { ...after, lat: 34 }], leg)).toBe(false);
    expect(legUnchanged([{ ...before, lng: 127 }, after], leg)).toBe(false);
    expect(legUnchanged([before, { ...after, transitMode: 'walk' }], leg)).toBe(false);
    expect(legUnchanged([before, stop('c', 15), after], leg)).toBe(false);
    expect(legUnchanged([before, { ...after, dayDate: '2031-05-02' }], leg)).toBe(false);
    expect(legUnchanged([before], leg)).toBe(false);
  });
});

describe('moving a stop up or down', () => {
  it('swaps it with its neighbour in the order shown, and not past either end', () => {
    const [a, b, c] = [stop('a', 10), stop('b', 20), stop('c', 30)];
    const stops = [c, a, b];
    expect(swapped(stops, b, -1)).toEqual([
      ['b', 10],
      ['a', 20],
    ]);
    expect(swapped(stops, a, -1)).toBeUndefined();
    expect(swapped(stops, c, 1)).toBeUndefined();
  });

  it('numbers the day afresh where stops share an order, moving only the two', () => {
    const [a, b] = [stop('a', 10), stop('b', 10)];
    expect(swapped([a, b], a, 1)).toEqual([['a', 20]]);
    // Three of one order: a moved down once is b, a, c — not past the whole group.
    const [x, y, z] = [stop('a', 10), stop('b', 10), stop('c', 10)];
    expect(swapped([x, y, z], x, 1)).toEqual([
      ['a', 20],
      ['c', 30],
    ]);
    // A tie elsewhere on the day that trading would break.
    const [p, q, r] = [stop('a', 10), stop('b', 20), stop('c', 20)];
    expect(swapped([p, q, r], p, 1)).toEqual([
      ['b', 10],
      ['a', 20],
      ['c', 30],
    ]);
  });
});

describe('measured legs a change of the stops makes another', () => {
  const legOf = { routePolyline: 'synthetic', distanceKm: 4.2, transitMinutes: 9 };
  const [a, b, c] = [stop('a', 10), stop('b', 20, legOf), stop('c', 30, legOf)];

  it('are none while the stops, their places and ways stay', () => {
    expect(staleLegs([a, b, c], [c, b, a])).toEqual([]);
    expect(staleLegs([a, b, c], [a, b, { ...c, title: 'Renamed' }])).toEqual([]);
  });

  it('are the leg into a stop moved and the leg out of it', () => {
    expect(staleLegs([a, b, c], [a, { ...b, lat: 34 }, c])).toEqual(['b', 'c']);
    expect(staleLegs([a, b, c], [{ ...a, lng: 127 }, b, c])).toEqual(['b']);
  });

  it('are the leg of a way changed, and those of stops put in another order', () => {
    expect(staleLegs([a, b, c], [a, { ...b, transitMode: 'walk' }, c])).toEqual(['b']);
    expect(staleLegs([a, b, c], [a, { ...b, sortOrder: 40 }, c])).toEqual(['b', 'c']);
  });

  it('are the leg after a stop taken away or put before it, or moved to another day', () => {
    expect(staleLegs([a, b, c], [a, c])).toEqual(['c']);
    expect(staleLegs([a, b, c], [a, stop('n', 15), b, c])).toEqual(['b']);
    expect(staleLegs([a, b, c], [a, { ...b, dayDate: '2031-05-02' }, c])).toEqual(['b', 'c']);
  });

  it('leave a leg with nothing measured alone', () => {
    const plain = stop('b', 20);
    expect(staleLegs([a, plain], [a, { ...plain, lat: 34 }])).toEqual([]);
  });
});

describe('the number of a day', () => {
  it('counts from the start date, a day left out keeping its place', () => {
    const numberOf = dayNumbering({ startDate: '2031-05-01' }, [{ dayDate: '2031-05-03' }]);
    expect(numberOf('2031-05-01')).toBe(1);
    expect(numberOf('2031-05-03')).toBe(3);
  });

  it('counts from the first day with a stop without a start date, as the server does', () => {
    const stops = [{ dayDate: '2031-05-04' }, { dayDate: '2031-05-02' }];
    expect(dayNumbering({ startDate: null }, stops)('2031-05-04')).toBe(3);
    expect(dayNumbering({ startDate: 'soon' }, stops)('2031-05-02')).toBe(1);
    expect(dayNumbering({ startDate: null }, [])('2031-05-02')).toBe(1);
  });
});
