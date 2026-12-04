/**
 * One trip on the screen: its snapshot (the four tabs at once), what the reader
 * may do with it, and every change, each followed by a fresh read so that the
 * computed parts (days, conflicts, settlement) stay the server's.
 *
 * Order: a read is shown only if no write began or ended while it was on the
 * way (`#generation`); one overtaken is read again once the writes settle.
 * Changes heard from others (`tripChanged`, a resync) and the echo of the
 * reader's own come together into one read (`#soon`).
 *
 * A change of the stops that makes a measured leg another (a place moved, the
 * way changed, another stop before it) clears that leg's route, distance and
 * time, so that neither the map nor the day's sums keep a journey no longer
 * planned (`staleLegs`).
 */
import { staleLegs } from '../logic/trip-timeline.ts';
import type { TripStop } from '../logic/trip-wire.ts';
import type { Container } from '../logic/wire.ts';

import type { ContainerPermissions } from './authority-types.ts';
import type { Backend } from './backend.ts';
import { BackendError, isBackendError } from './problems.ts';
import type {
  TripDraft,
  TripListName,
  TripLists,
  TripSettings,
  TripSettingsUpdate,
  TripSnapshot,
  Trips,
  TripStopDemoteRequest,
  TripWishlistPromoteRequest,
} from './trip-types.ts';
import type { ActiveTrip } from './workspace-types.ts';

export type TripStatus = 'loading' | 'ready' | 'missing' | 'failed';

/** A leg's measurement cleared: its route is to be asked for again. */
const UNMEASURED = { routePolyline: null, distanceKm: null, transitMinutes: null } as const;

/** Loads the trips' calls of `backend`, or refuses where it has none. */
export async function tripsOf(backend: Backend): Promise<Trips> {
  if (!backend.trips) throw new BackendError(404, { detail: 'no trips here' });
  return backend.trips();
}

/** Makes a trip in the workspace; the caller shows it in the sidebar and opens it. */
export async function createTrip(
  backend: Backend,
  workspaceId: string,
  draft: TripDraft,
): Promise<Container> {
  return (await tripsOf(backend)).createTrip(workspaceId, draft);
}

/** A trip on the page; the shell knows it as `ActiveTrip` (`Workspace.activateContainer`). */
export class TripStore implements ActiveTrip {
  readonly kind = 'trip' as const;
  readonly workspaceId: string;
  readonly tripId: string;
  readonly #backend: Backend;
  snapshot = $state.raw<TripSnapshot | undefined>(undefined);
  status = $state<TripStatus>('loading');
  permissions = $state.raw<ContainerPermissions | undefined>(undefined);
  /** The last refusal of a change, for the screen to say; cleared by the next change. */
  problem = $state.raw<unknown>(undefined);
  /** Writes on the way. */
  pending = $state(0);
  readonly canEdit = $derived(this.permissions?.canEdit ?? false);
  readonly canShare = $derived(this.permissions?.canShare ?? false);
  readonly canDelete = $derived(this.permissions?.canDelete ?? false);
  /**
   * Never, here: a trip is joined by being added to it, and its screen has no
   * way to join. What the reader may do (`permissions`) does not tell one who
   * reads an open trip without being on it from a member who only reads it.
   */
  readonly joinable = false;

  #trips: Promise<Trips> | undefined;
  #generation = 0;
  #reading: AbortController | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #stop: (() => void) | undefined;
  #closed = false;
  /** Deleted, as heard: no later read shows it again. */
  #gone = false;
  /** The trip as last read, with the writes the server has taken since. */
  #confirmed: TripSnapshot | undefined;
  /** Changes shown before the server has taken them, in the order they were made. */
  readonly #shown: ((snapshot: TripSnapshot) => TripSnapshot)[] = [];
  /** Reads of the permissions asked; an answer to an older one than the last is dropped. */
  #askedPermissions = 0;
  /** The last save of a rate on its way: the next waits for it (`setRate`). */
  #rates: Promise<unknown> = Promise.resolve();

  constructor(backend: Backend, workspaceId: string, tripId: string) {
    this.#backend = backend;
    this.workspaceId = workspaceId;
    this.tripId = tripId;
  }

  #api(): Promise<Trips> {
    // A chunk that failed to load is asked for again by the next call (Try again).
    return (this.#trips ??= tripsOf(this.#backend).catch((error: unknown) => {
      this.#trips = undefined;
      throw error;
    }));
  }

  /** Starts: the first read, the permissions, and listening to changes. */
  open(): void {
    this.#stop = this.#backend.watchContainer(this.tripId, (change) => {
      if (change.kind === 'trip' || change.kind === 'resync' || change.kind === 'container') {
        this.#soon();
        // The trip's sharing may have changed with it: who may edit is asked again.
        if (change.kind !== 'trip') this.#readPermissions();
      } else if (change.kind === 'members' || change.kind === 'workspaceRole') {
        // A role given or taken, on the trip or in its workspace: who may edit is asked again.
        this.#readPermissions();
      } else if (change.kind === 'containerDeleted' && change.containerId === this.tripId) {
        // Gone: a read already on its way is not to bring it back.
        this.#gone = true;
        this.#generation += 1;
        this.#reading?.abort();
        clearTimeout(this.#timer);
        this.#markMissing();
      }
    });
    void this.load();
    this.#readPermissions();
  }

  /**
   * Not there: deleted, or no longer to be read. Nothing of it is kept to be shown (the
   * bar's title, icon and star, the page's name), nor who may delete it, and an answer
   * about that already on its way is dropped.
   */
  #markMissing(): void {
    this.#askedPermissions += 1;
    this.snapshot = undefined;
    this.#confirmed = undefined;
    this.permissions = undefined;
    this.status = 'missing';
  }

  #readPermissions(): void {
    this.#askedPermissions += 1;
    const asked = this.#askedPermissions;
    void this.#backend.myPermissions(this.tripId).then(
      (permissions) => {
        if (!this.#closed && asked === this.#askedPermissions) this.permissions = permissions;
      },
      () => undefined,
    );
  }

  /** The trip as last read; none before the first read. */
  get trip(): Container | undefined {
    return this.snapshot?.container;
  }

  /** Stops; again, as when the workspace closes it before its page does, changes nothing. */
  close(): void {
    this.#closed = true;
    this.#stop?.();
    this.#stop = undefined;
    this.#reading?.abort();
    clearTimeout(this.#timer);
  }

  get closed(): boolean {
    return this.#closed;
  }

  #soon(): void {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => {
      if (this.pending === 0) void this.load();
    }, 120);
  }

  /** Reads the trip; a read overtaken by a write is dropped and asked again. */
  async load(): Promise<void> {
    if (this.#closed || this.#gone) return;
    this.#reading?.abort();
    const reading = new AbortController();
    this.#reading = reading;
    const generation = this.#generation;
    try {
      const api = await this.#api();
      const read = await api.snapshot(this.workspaceId, this.tripId, reading.signal);
      // Closing gives the reading up, too.
      if (reading.signal.aborted) return;
      if (generation !== this.#generation) {
        if (this.pending === 0) this.#soon();
        return;
      }
      this.#confirmed = read;
      this.snapshot = read;
      this.status = 'ready';
    } catch (error) {
      if (reading.signal.aborted) return;
      if (isBackendError(error) && (error.status === 404 || error.status === 403)) {
        this.#markMissing();
      } else if (!this.snapshot) {
        this.status = 'failed';
      }
    }
  }

  /** Runs a write, then reads the trip again; a refusal is kept in `problem` and thrown. */
  async #write<T>(
    run: (api: Trips) => Promise<T>,
    local?: (snapshot: TripSnapshot) => TripSnapshot,
  ): Promise<T> {
    this.#generation += 1;
    this.pending += 1;
    this.problem = undefined;
    if (local && this.snapshot) {
      this.#shown.push(local);
      this.snapshot = local(this.snapshot);
    }
    try {
      const done = await run(await this.#api());
      if (local && this.#unshow(local) && this.#confirmed) {
        this.#confirmed = local(this.#confirmed);
      }
      return done;
    } catch (error) {
      this.problem = error;
      // Refused: the change leaves what is shown now, not only once a read succeeds; the
      // changes still on their way stay shown over what the server has taken.
      if (local && this.#unshow(local) && this.#confirmed) {
        this.snapshot = this.#shown.reduce((shown, change) => change(shown), this.#confirmed);
      }
      throw error;
    } finally {
      this.#generation += 1;
      this.pending -= 1;
      if (this.pending === 0) void this.load();
    }
  }

  /** Takes a change off the list of those shown; whether it was there. */
  #unshow(change: (snapshot: TripSnapshot) => TripSnapshot): boolean {
    const at = this.#shown.indexOf(change);
    if (at >= 0) this.#shown.splice(at, 1);
    return at >= 0;
  }

  add<L extends TripListName>(list: L, draft: TripLists[L]['draft']): Promise<TripLists[L]['row']> {
    const written = this.#write((api) => api.add(this.workspaceId, this.tripId, list, draft));
    return list === 'stops'
      ? written.then((row) => this.#afterNewStop(row as TripStop, row))
      : written;
  }

  patch<L extends TripListName>(
    list: L,
    id: string,
    patch: TripLists[L]['patch'],
  ): Promise<TripLists[L]['row']> {
    const change =
      (fields: object) =>
      (snapshot: TripSnapshot): TripSnapshot =>
        withRow(snapshot, list, id, (row) => ({ ...row, ...defined(fields) }));
    const stale = list === 'stops' ? this.#staleAfter(change(patch)) : [];
    // The stop's own leg is cleared in the same write; its neighbours' after it.
    const own = stale.includes(id) ? { ...patch, ...UNMEASURED } : patch;
    return this.#unmeasureAfter(
      this.#write((api) => api.patch(this.workspaceId, this.tripId, list, id, own), change(own)),
      stale.filter((one) => one !== id),
    );
  }

  remove(list: TripListName, id: string): Promise<void> {
    const change = (snapshot: TripSnapshot): TripSnapshot =>
      withRow(snapshot, list, id, () => undefined);
    const stale = list === 'stops' ? this.#staleAfter(change) : [];
    return this.#unmeasureAfter(
      this.#write((api) => api.remove(this.workspaceId, this.tripId, list, id), change),
      stale,
    );
  }

  /** The stops whose measured leg `change` makes another (`staleLegs`). */
  #staleAfter(change: (snapshot: TripSnapshot) => TripSnapshot): string[] {
    const shown = this.snapshot;
    return shown ? staleLegs(shown.stops, change(shown).stops) : [];
  }

  /** Once `written` is done, clears the measured legs of `stops`; its answer, whatever they do. */
  async #unmeasureAfter<T>(written: Promise<T>, stops: readonly string[]): Promise<T> {
    const done = await written;
    // A clearing refused leaves its leg as it was, told in `problem`; the change itself is made.
    await Promise.allSettled(stops.map((id) => this.patch('stops', id, UNMEASURED)));
    return done;
  }

  /** After a stop is made (added, or from Plan B): the legs it comes between are cleared. */
  #afterNewStop<T>(stop: TripStop, answer: T): Promise<T> {
    const others = (this.snapshot?.stops ?? []).filter((one) => one.id !== stop.id);
    return this.#unmeasureAfter(Promise.resolve(answer), staleLegs(others, [...others, stop]));
  }

  putSettings(update: TripSettingsUpdate) {
    return this.#write(
      (api) => api.putSettings(this.workspaceId, this.tripId, update),
      (snapshot) => ({ ...snapshot, settings: settingsAfter(snapshot.settings, update) }),
    );
  }

  /**
   * Saves the rate of one currency to the home one. Rates are saved as one map,
   * so each save waits for the one before it and is made over the rates as they
   * are then: two saves never undo each other's currency.
   */
  setRate(currency: string, rate: number): Promise<void> {
    const saving = this.#rates
      .catch(() => undefined)
      .then(async () => {
        const rates = this.snapshot?.settings.exchangeRates ?? {};
        await this.putSettings({ exchangeRates: { ...rates, [currency]: rate } });
      });
    this.#rates = saving;
    return saving;
  }

  shiftDay(dayDate: string, fromStopId: string, delta: number) {
    return this.#write((api) =>
      api.shiftDay(this.workspaceId, this.tripId, dayDate, fromStopId, delta),
    );
  }

  promote(itemId: string, ask: TripWishlistPromoteRequest) {
    return this.#write((api) => api.promote(this.workspaceId, this.tripId, itemId, ask)).then(
      (stop) => this.#afterNewStop(stop, stop),
    );
  }

  demote(stopId: string, ask: TripStopDemoteRequest) {
    const stale = this.#staleAfter((snapshot) =>
      withRow(snapshot, 'stops', stopId, () => undefined),
    );
    return this.#unmeasureAfter(
      this.#write((api) => api.demote(this.workspaceId, this.tripId, stopId, ask)),
      stale,
    );
  }

  /** The trips' calls, for what reads without changing (geo, exports). */
  api(): Promise<Trips> {
    return this.#api();
  }
}

/** The settings once `update` is saved: what it names, a `null` date cleared and other `null`s kept. */
function settingsAfter(settings: TripSettings, update: TripSettingsUpdate): TripSettings {
  const next: Record<string, unknown> = { ...settings };
  for (const [key, value] of Object.entries(update)) {
    if (value === undefined || (value === null && key !== 'startDate' && key !== 'endDate'))
      continue;
    next[key] = value;
  }
  return next as unknown as TripSettings;
}

/** The fields of a patch that it sets (absent ones and `null`s of fields kept are left out). */
function defined<T extends object>(patch: T): Partial<T> {
  return Object.fromEntries(Object.entries(patch).filter(([, v]) => v !== undefined)) as Partial<T>;
}

const SNAPSHOT_LISTS = {
  stops: 'stops',
  bookings: 'bookings',
  travelers: 'travelers',
  expenses: 'expenses',
  packing: 'packingItems',
  tasks: 'tasks',
  contacts: 'contacts',
  wishlist: 'wishlist',
} as const satisfies Record<TripListName, keyof TripSnapshot>;

/** The snapshot with the row `id` of `list` changed (or gone, for `undefined`). */
function withRow<L extends TripListName>(
  snapshot: TripSnapshot,
  list: L,
  id: string,
  change: (row: TripLists[L]['row']) => TripLists[L]['row'] | undefined,
): TripSnapshot {
  const key = SNAPSHOT_LISTS[list];
  const rows = snapshot[key] as TripLists[L]['row'][];
  const next = rows.flatMap((row) => (row.id === id ? (change(row) ?? []) : [row]));
  return { ...snapshot, [key]: next };
}
