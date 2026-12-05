/**
 * A trip's store over the memory backend, as over the server: an own-space
 * trip keeps its places (no map service until its owner opts in), changes
 * show at once and are read back, a refused change is told and undone, a
 * change elsewhere is read again, and a read that a change (or the trip's
 * deletion) overtook is dropped rather than shown. A refused change leaves the
 * screen even when the read after it fails; rates are saved one after another;
 * who may edit is asked again when the trip's sharing changes. A trip's copy
 * takes its plan, and its files are well formed. Every name and place is made up.
 */

/** A backend over `trips`, telling its changes to `tell`, with `permissions` asked by turns. */
function stubBackend(
  trips: Trips,
  permissions: (id: string) => Promise<unknown> = () => new Promise(() => undefined),
  tell?: (listen: (change: { kind: string }) => void) => void,
): Backend {
  return {
    trips: () => Promise.resolve(trips),
    watchContainer: (_id: string, listen: (change: { kind: string }) => void) => {
      tell?.(listen);
      return () => undefined;
    },
    myPermissions: permissions,
  } as unknown as Backend;
}
import { afterEach, describe, expect, it, vi } from 'vitest';

import { isBackendError, type Backend } from '$lib/state/backend.ts';
import { MemoryBackend } from '$lib/state/memory/backend.ts';
import { seedWorld } from '$lib/state/memory/seed.ts';
import { ownSpaceOf } from '$lib/state/memory/spaces.ts';
import { exportText } from '$lib/state/memory/trip-exports.ts';
import { createTrip, TripStore } from '$lib/state/trip.svelte.ts';
import type { TripSnapshot, Trips } from '$lib/state/trip-types.ts';

function makeEnv() {
  const { world, readerId } = seedWorld([]);
  const backend = new MemoryBackend(world, readerId);
  return {
    world,
    readerId,
    backend,
    shared: world.workspace.id,
    own: ownSpaceOf(world, readerId).id,
  };
}

const stores: TripStore[] = [];
afterEach(() => {
  for (const store of stores.splice(0)) store.close();
  vi.useRealTimers();
});

async function openStore(
  backend: Backend,
  workspaceId: string,
  tripId: string,
): Promise<TripStore> {
  const store = new TripStore(backend, workspaceId, tripId);
  stores.push(store);
  store.open();
  await vi.waitFor(() => {
    expect(store.status).toBe('ready');
  });
  return store;
}

describe('a trip in memory', () => {
  it('keeps an own-space trip to itself and lets a shared one use the map service', async () => {
    const { world, backend, shared, own } = makeEnv();
    world.tripGeo = { enabled: true, hasKey: true, keyHint: '…abcd', updatedAt: 1 };
    const mine = await createTrip(backend, own, { title: 'Solo trip', visibility: 'open' });
    const ours = await createTrip(backend, shared, { title: 'Team trip', visibility: 'open' });
    expect(mine.visibility).toBe('private');
    const trips = await backend.trips();
    const personal = await trips.snapshot(own, mine.id);
    expect(personal.settings.allowExternalGeo).toBe(false);
    expect(personal.geoStatus.externalGeoAllowed).toBe(false);
    const refusal = await trips.searchPlaces(own, mine.id, 'cafe').catch((error: unknown) => error);
    expect(isBackendError(refusal) && refusal.reason).toBe('external_geo_disabled');
    const estimate = await trips.computeRoute(
      own,
      mine.id,
      { lat: 37.5, lng: 127 },
      { lat: 37.6, lng: 127.1 },
      'drive',
    );
    expect(estimate.source).toBe('haversine_estimate');
    expect((await trips.snapshot(shared, ours.id)).geoStatus.externalGeoAllowed).toBe(true);

    await trips.putSettings(own, mine.id, { allowExternalGeo: true });
    expect((await trips.snapshot(own, mine.id)).geoStatus.externalGeoAllowed).toBe(true);
  });

  it('shows a change at once, reads it back, and ripples a day', async () => {
    const { backend, shared } = makeEnv();
    const trip = await createTrip(backend, shared, { title: 'Coast', visibility: 'open' });
    const store = await openStore(backend, shared, trip.id);
    const first = await store.add('stops', {
      title: 'Lookout',
      dayDate: '2031-05-01',
      arriveTime: '09:00',
      departTime: '10:05',
    });
    const second = await store.add('stops', {
      title: 'Harbor',
      dayDate: '2031-05-01',
      arriveTime: '10:20',
      transitMinutes: 35,
    });
    await vi.waitFor(() => {
      expect(
        store.snapshot?.stops.find((one) => one.id === second.id)?.transitConflictMinutes,
      ).toBe(20);
    });

    const patching = store.patch('stops', first.id, { title: 'Sunrise lookout' });
    expect(store.snapshot?.stops.find((one) => one.id === first.id)?.title).toBe('Sunrise lookout');
    await patching;

    await store.shiftDay('2031-05-01', second.id, 30);
    await vi.waitFor(() => {
      const moved = store.snapshot?.stops.find((one) => one.id === second.id);
      expect(moved?.arriveTime).toBe('10:50');
      expect(moved?.transitConflictMinutes).toBeNull();
    });
    expect(store.snapshot?.days.map((day) => day.dayDate)).toEqual(['2031-05-01']);
  });

  it('tells a refused change and shows what is saved again', async () => {
    const { backend, shared } = makeEnv();
    const trip = await createTrip(backend, shared, { title: 'Hills', visibility: 'open' });
    const store = await openStore(backend, shared, trip.id);
    const stop = await store.add('stops', { title: 'Pass', dayDate: '2031-07-01' });
    const refused = await store
      .patch('stops', stop.id, { dayDate: 'someday' })
      .catch((error: unknown) => error);
    expect(isBackendError(refused) && refused.status).toBe(400);
    expect(store.problem).toBe(refused);
    await vi.waitFor(() => {
      expect(store.snapshot?.stops.find((one) => one.id === stop.id)?.dayDate).toBe('2031-07-01');
    });
  });

  it('reads again when the trip changes elsewhere', async () => {
    const { world, readerId, backend, shared } = makeEnv();
    const trip = await createTrip(backend, shared, { title: 'Islands', visibility: 'open' });
    const store = await openStore(backend, shared, trip.id);
    const elsewhere = await new MemoryBackend(world, readerId).trips();
    await elsewhere.add(shared, trip.id, 'packing', { title: 'Sunscreen', scope: 'shared' });
    await vi.waitFor(() => {
      expect(store.snapshot?.packingItems.map((item) => item.title)).toEqual(['Sunscreen']);
    });
  });

  it('keeps a deleted trip gone when a read from before it arrives', async () => {
    let answer: ((snapshot: TripSnapshot) => void) | undefined;
    let tell: ((change: { kind: string; containerId?: string }) => void) | undefined;
    const { backend, shared } = makeEnv();
    const real = await backend.trips();
    const trip = await createTrip(backend, shared, { title: 'Delta', visibility: 'open' });
    const before = await real.snapshot(shared, trip.id);
    // The first read waits to be answered by hand, after the deletion is heard.
    const slow = {
      snapshot: () => new Promise<TripSnapshot>((resolve) => (answer = resolve)),
    } as unknown as Trips;
    const store = new TripStore(
      {
        trips: () => Promise.resolve(slow),
        watchContainer: (_id: string, listen: NonNullable<typeof tell>) => {
          tell = listen;
          return () => undefined;
        },
        myPermissions: () => new Promise(() => undefined),
      } as unknown as Backend,
      shared,
      trip.id,
    );
    stores.push(store);
    store.open();
    await vi.waitFor(() => {
      expect(answer).toBeDefined();
    });
    tell?.({ kind: 'containerDeleted', containerId: trip.id });
    answer?.(before);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(store.status).toBe('missing');
    expect(store.snapshot).toBeUndefined();
  });

  it('drops a read that a change overtook', async () => {
    let answer: ((snapshot: TripSnapshot) => void) | undefined;
    const { backend, shared } = makeEnv();
    const real = await backend.trips();
    const trip = await createTrip(backend, shared, { title: 'Valley', visibility: 'open' });
    const before = await real.snapshot(shared, trip.id);
    // Only what the store calls: the first read waits until it is answered by hand.
    const slow = {
      snapshot: (...args: Parameters<Trips['snapshot']>) =>
        answer
          ? real.snapshot(...args)
          : new Promise<TripSnapshot>((resolve) => (answer = resolve)),
      putSettings: (...args: Parameters<Trips['putSettings']>) => real.putSettings(...args),
    } as unknown as Trips;
    const store = new TripStore(
      {
        trips: () => Promise.resolve(slow),
        watchContainer: () => () => undefined,
        myPermissions: (id: string) => backend.myPermissions(id),
      } as unknown as Backend,
      shared,
      trip.id,
    );
    stores.push(store);
    const reading = store.load();
    await vi.waitFor(() => {
      expect(answer).toBeDefined();
    });
    const stale = { ...before, settings: { ...before.settings, homeCurrency: 'KRW' } };
    store.snapshot = before;
    const writing = store.putSettings({ homeCurrency: 'JPY' });
    answer?.(stale);
    await reading;
    expect(store.snapshot.settings.homeCurrency).toBe('JPY');
    await writing;
    await vi.waitFor(() => {
      expect(store.snapshot?.settings.homeCurrency).toBe('JPY');
    });
  });

  it('takes a refused change off the trip at once, even when the read after it fails', async () => {
    const { backend, shared } = makeEnv();
    const real = await backend.trips();
    const trip = await createTrip(backend, shared, { title: 'Ridge', visibility: 'open' });
    const made = await real.add(shared, trip.id, 'stops', { title: 'Pass', dayDate: '2031-07-01' });
    let reads = 0;
    let finish: (() => void) | undefined;
    // The first read answers; the rest fail (offline). A title is taken late, parking never.
    const offline = {
      snapshot: (...args: Parameters<Trips['snapshot']>) => {
        reads += 1;
        return reads === 1 ? real.snapshot(...args) : Promise.reject(new Error('offline'));
      },
      patch: (_w: string, _t: string, _l: string, _id: string, patch: { title?: string }) =>
        patch.title
          ? new Promise((resolve) => {
              finish = () => {
                resolve({});
              };
            })
          : Promise.reject(new Error('refused')),
    } as unknown as Trips;
    const store = await openStore(stubBackend(offline), shared, trip.id);
    const titled = store.patch('stops', made.id, { title: 'Summit' });
    const refused = await store
      .patch('stops', made.id, { parking: 'Lot C' })
      .catch((error: unknown) => error);
    expect(refused).toBeInstanceOf(Error);
    const shown = () => store.snapshot?.stops.find((one) => one.id === made.id);
    // The refused parking is gone; the title still on its way stays.
    expect(shown()?.parking).toBe('');
    expect(shown()?.title).toBe('Summit');
    finish?.();
    await titled;
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(shown()?.title).toBe('Summit');
    expect(store.status).toBe('ready');
  });

  it('saves rates one after another, each over the rates saved before it', async () => {
    const { backend, shared } = makeEnv();
    const real = await backend.trips();
    const trip = await createTrip(backend, shared, { title: 'Bay', visibility: 'open' });
    const sent: Record<string, number>[] = [];
    let release: (() => void) | undefined;
    const slow = {
      snapshot: (...args: Parameters<Trips['snapshot']>) => real.snapshot(...args),
      putSettings: async (
        workspaceId: string,
        tripId: string,
        update: { exchangeRates: Record<string, number> },
      ) => {
        sent.push({ ...update.exchangeRates });
        if (sent.length === 1) await new Promise<void>((resolve) => (release = resolve));
        return real.putSettings(workspaceId, tripId, update);
      },
    } as unknown as Trips;
    const store = await openStore(stubBackend(slow), shared, trip.id);
    const usd = store.setRate('USD', 1350);
    const jpy = store.setRate('JPY', 9.1);
    await vi.waitFor(() => {
      expect(release).toBeDefined();
    });
    // The second waits for the first, rather than racing it with a map that lacks USD.
    expect(sent).toEqual([{ USD: 1350 }]);
    release?.();
    await Promise.all([usd, jpy]);
    expect(sent[1]).toEqual({ USD: 1350, JPY: 9.1 });
    expect((await real.snapshot(shared, trip.id)).settings.exchangeRates).toEqual({
      USD: 1350,
      JPY: 9.1,
    });
  });

  it('asks again who may edit when the sharing of the trip changes', async () => {
    const { backend, shared } = makeEnv();
    const real = await backend.trips();
    const trip = await createTrip(backend, shared, { title: 'Pier', visibility: 'open' });
    let tell: ((change: { kind: string }) => void) | undefined;
    let asked = 0;
    const store = await openStore(
      stubBackend(
        real,
        () => {
          asked += 1;
          return Promise.resolve({ canEdit: asked > 1, canShare: false });
        },
        (listen) => (tell = listen),
      ),
      shared,
      trip.id,
    );
    await vi.waitFor(() => {
      expect(store.permissions).toBeDefined();
    });
    expect(store.canEdit).toBe(false);
    tell?.({ kind: 'container' });
    await vi.waitFor(() => {
      expect(store.canEdit).toBe(true);
    });
    // A role taken away (the members heard changed) is asked again, too.
    asked = 0;
    tell?.({ kind: 'members' });
    await vi.waitFor(() => {
      expect(store.canEdit).toBe(false);
    });
    // So is a role in the workspace (the reader's own, as told), given back.
    tell?.({ kind: 'workspaceRole' });
    await vi.waitFor(() => {
      expect(store.canEdit).toBe(true);
    });
  });

  it('asks for the trip chunk again after it failed to load', async () => {
    const { backend, shared } = makeEnv();
    const real = await backend.trips();
    const trip = await createTrip(backend, shared, { title: 'Cove', visibility: 'open' });
    let tries = 0;
    const flaky = {
      ...stubBackend(real),
      trips: () => {
        tries += 1;
        return tries === 1 ? Promise.reject(new Error('offline')) : Promise.resolve(real);
      },
    } as unknown as Backend;
    const store = new TripStore(flaky, shared, trip.id);
    store.open();
    await vi.waitFor(() => {
      expect(store.status).toBe('failed');
    });
    await store.load();
    expect(store.status).toBe('ready');
    expect(tries).toBe(2);
    store.close();
  });

  it('clears the measured legs a change of the stops makes another, and no others', async () => {
    const { backend, shared } = makeEnv();
    const real = await backend.trips();
    const trip = await createTrip(backend, shared, { title: 'Coast', visibility: 'open' });
    const day = '2031-06-01';
    const measured = { routePolyline: '_p~iF~ps|U', distanceKm: 12.5, transitMinutes: 20 };
    const made: string[] = [];
    for (const [index, title] of ['North', 'Middle', 'South', 'Last'].entries()) {
      const row = await real.add(shared, trip.id, 'stops', {
        title,
        dayDate: day,
        sortOrder: (index + 1) * 10,
        lat: 33 + index / 10,
        lng: 126.5,
        ...(index > 0 ? measured : {}),
      });
      made.push(row.id);
    }
    const [, middle, south, last] = made as [string, string, string, string];
    const store = await openStore(backend, shared, trip.id);
    const legOf = async (id: string) => {
      const row = (await real.snapshot(shared, trip.id)).stops.find((one) => one.id === id);
      return [row?.routePolyline ?? null, row?.distanceKm ?? null, row?.transitMinutes ?? null];
    };
    const kept = ['_p~iF~ps|U', 12.5, 20];
    const cleared = [null, null, null];

    // The middle stop moved: its leg in and the leg out of it; the last is left.
    await store.patch('stops', middle, { lat: 35 });
    expect(await legOf(middle)).toEqual(cleared);
    expect(await legOf(south)).toEqual(cleared);
    expect(await legOf(last)).toEqual(kept);
    expect(store.snapshot?.stops.find((one) => one.id === middle)?.distanceKm ?? null).toBeNull();

    // A title changed leaves every leg as it is.
    await store.patch('stops', last, { title: 'Last of all' });
    expect(await legOf(last)).toEqual(kept);

    // The stop before the last taken away: the last's leg is of another start now.
    await store.remove('stops', south);
    expect(await legOf(last)).toEqual(cleared);
    expect(store.problem).toBeUndefined();
    store.close();
  });
});

describe('a trip copied and exported in memory', () => {
  it('copies a trip with its plan, so that the copy opens', async () => {
    const { backend, shared } = makeEnv();
    const trips = await backend.trips();
    const trip = await createTrip(backend, shared, { title: 'Delta', visibility: 'open' });
    await trips.add(shared, trip.id, 'stops', { title: 'Lookout', dayDate: '2031-05-01' });
    const copy = await backend.duplicateContainer(trip.id, false, shared);
    const read = await trips.snapshot(shared, copy.id);
    expect(read.stops.map((one) => one.title)).toEqual(['Lookout']);
    expect(read.settings.containerId).toBe(copy.id);
    expect(read.stops[0]?.containerId).toBe(copy.id);
  });

  it('writes GPX in its namespace and events with a stamp and an end only after the start', async () => {
    const { backend, shared } = makeEnv();
    const trips = await backend.trips();
    const trip = await createTrip(backend, shared, { title: 'Hills', visibility: 'open' });
    await trips.add(shared, trip.id, 'stops', {
      title: 'Pass\rView',
      dayDate: '2031-05-01',
      arriveTime: '09:00',
      lat: 33.4,
      lng: 126.5,
    });
    const snapshot = await trips.snapshot(shared, trip.id);
    expect(exportText(snapshot, 'gpx')).toContain('xmlns="http://www.topografix.com/GPX/1/1"');
    const ics = exportText(snapshot, 'ics');
    expect(ics).toMatch(/\r\nDTSTAMP:\d{8}T\d{6}Z\r\n/);
    expect(ics).toContain('DTSTART:20310501T090000');
    expect(ics).not.toContain('DTEND');
    expect(ics).toContain('SUMMARY:Pass\\nView');
  });
});
