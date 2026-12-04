/**
 * The trip of a public link, read by a companion who is not signed in: fetched
 * with the trip screen, the first time a shared trip is opened.
 */
import type { SharedTripSnapshot } from '../state/trip-types.ts';

import { containerOf, type Schemas } from './convert.ts';
import type { Http } from './http.ts';

/** A trip read by its public link (`getSharedTrip`): its plan, naming nobody. */
export async function sharedTripOf(
  http: Http,
  containerId: string,
  readToken: string,
  signal?: AbortSignal,
): Promise<SharedTripSnapshot> {
  const read = await http.request<Schemas['SharedTripSnapshot']>(
    '/api/v1/shared/{containerId}/trip',
    { containerId },
    { query: { readToken }, ...(signal ? { signal } : {}) },
  );
  return { ...read, container: containerOf(read.container) };
}
