/**
 * A trip that is no longer there, deleted or no longer to be read: its store
 * keeps nothing of it to show (the bar's title, icon and star, the page's name)
 * nor who might delete it, so that only the page saying it is not there shows.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { BackendError, type Backend } from '$lib/state/backend.ts';
import { MemoryBackend } from '$lib/state/memory/backend.ts';
import { seedWorld } from '$lib/state/memory/seed.ts';
import { createTrip, TripStore } from '$lib/state/trip.svelte.ts';
import type { Trips } from '$lib/state/trip-types.ts';

type Change = { kind: string; containerId?: string };

const stores: TripStore[] = [];
afterEach(() => {
  for (const store of stores.splice(0)) store.close();
});

/** A store over a trip read once, whose later reads are refused with `refuse`, if given. */
async function readOnce(refuse?: 403 | 404) {
  const { world, readerId } = seedWorld([]);
  const backend = new MemoryBackend(world, readerId);
  const shared = world.workspace.id;
  const trip = await createTrip(backend, shared, { title: 'Ridge', visibility: 'open' });
  const before = await (await backend.trips()).snapshot(shared, trip.id);
  let reads = 0;
  let tell: ((change: Change) => void) | undefined;
  // Who may delete it is answered by hand, in the order asked.
  const answers: ((permissions: unknown) => void)[] = [];
  const trips = {
    snapshot: () =>
      reads++ === 0 || refuse === undefined
        ? Promise.resolve(before)
        : Promise.reject(new BackendError(refuse)),
  } as unknown as Trips;
  const stub = {
    trips: () => Promise.resolve(trips),
    watchContainer: (_id: string, listen: (change: Change) => void) => {
      tell = listen;
      return () => undefined;
    },
    myPermissions: () => new Promise((answer) => answers.push(answer)),
  } as unknown as Backend;
  const store = new TripStore(stub, shared, trip.id);
  stores.push(store);
  store.open();
  answers.shift()?.({ canDelete: true });
  await vi.waitFor(() => {
    expect([store.status, store.permissions?.canDelete]).toEqual(['ready', true]);
  });
  return { store, tripId: trip.id, tell: (change: Change) => tell?.(change), answers };
}

function forgotten(store: TripStore): void {
  expect(store.status).toBe('missing');
  expect([store.snapshot, store.trip, store.permissions]).toEqual([
    undefined,
    undefined,
    undefined,
  ]);
}

describe('a trip that is no longer there', () => {
  it('deleted, keeps nothing of it to show, nor who may delete it, even an answer on its way', async () => {
    const { store, tripId, tell, answers } = await readOnce();
    tell({ kind: 'members' });
    tell({ kind: 'containerDeleted', containerId: tripId });
    forgotten(store);
    answers.shift()?.({ canDelete: true });
    await new Promise((resolve) => setTimeout(resolve, 0));
    forgotten(store);
  });

  it.each([404, 403] as const)(
    'read again and refused (%i), keeps nothing of it to show',
    async (status) => {
      const { store } = await readOnce(status);
      await store.load();
      forgotten(store);
    },
  );
});
