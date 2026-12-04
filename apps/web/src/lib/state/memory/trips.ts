/**
 * Trips in memory, answering as the server does (`api/trips.ts`): fetched with
 * the trip screen, the first time one is opened. The map service is the one
 * of the organization in memory (`World.tripGeo`): without a key it is none,
 * the routes are estimated offline, and there is no picture of a map.
 */
import { estimateRoute, planDayShift } from '../../logic/trip-days.ts';
import { parseLocationText } from '../../logic/trip-location.ts';
import { encodePolyline, geodesicPoints } from '../../logic/trip-polyline.ts';
import { createBoard, type Container } from '../../logic/wire.ts';
import type { DownloadedFile } from '../backend-model.ts';
import type {
  StaticMapAsk,
  TripDraft,
  TripExportFormat,
  TripGeoStatus,
  TripListName,
  TripLists,
  TripPlaceCandidate,
  Trips,
  TripSettingsUpdate,
  TripSnapshot,
  TripStopDemoteRequest,
  TripTransitMode,
  TripWishlistPromoteRequest,
} from '../trip-types.ts';

import { fileAsNew } from './categories.ts';
import { memberRole } from './container-access.ts';
import { fail } from './refuse.ts';
import { copy, memberOf } from './shapes.ts';
import { checkWorkspace } from './spaces.ts';
import { exportText } from './trip-exports.ts';
import { emptyTrip, newRow, patched, snapshotOf, type MemoryTripData } from './trip-rows.ts';
import type { World } from './world.ts';

export class MemoryTrips implements Trips {
  readonly #world: World;
  readonly #userId: string;
  readonly #gate: () => Promise<void>;

  constructor(world: World, userId: string, gate: () => Promise<void>) {
    this.#world = world;
    this.#userId = userId;
    this.#gate = gate;
  }

  #personal(workspaceId: string): boolean {
    return [...this.#world.ownSpaces.values()].some((space) => space.id === workspaceId);
  }

  /** The trip, read: 404 for none or one the reader cannot see. */
  #read(workspaceId: string, tripId: string): { container: Container; trip: MemoryTripData } {
    checkWorkspace(this.#world, this.#userId, workspaceId);
    memberRole(this.#world, this.#userId, tripId, 'trip');
    const container = this.#world.containers.get(tripId);
    const trip = this.#world.trips.get(tripId);
    if (container?.workspaceId !== workspaceId || !trip) fail(404, 'no such trip');
    return { container, trip };
  }

  /** The trip, to be changed: 403 for a reader who only reads it. */
  #write(workspaceId: string, tripId: string): MemoryTripData {
    const { trip } = this.#read(workspaceId, tripId);
    const role = memberRole(this.#world, this.#userId, tripId, 'trip');
    if (role !== 'admin' && role !== 'editor') fail(403, 'access denied to trip');
    return trip;
  }

  /** Tells the trip's readers that a part of it changed, as `tripChanged` does. */
  #told(tripId: string, area: string): void {
    this.#world.tellContainer(tripId, { kind: 'trip', containerId: tripId, area });
  }

  #geoStatus(settings: MemoryTripData['settings']): TripGeoStatus {
    const geo = this.#world.tripGeo;
    const usable = geo.enabled && geo.hasKey;
    return {
      effectiveSource: geo.hasKey ? 'org' : 'none',
      externalGeoAllowed: settings.allowExternalGeo && usable,
      operatorKeyAvailable: false,
    };
  }

  #geoAllowed(workspaceId: string, tripId: string): void {
    const { trip } = this.#read(workspaceId, tripId);
    const geo = this.#world.tripGeo;
    if (!geo.hasKey) fail(503, 'no map service is set up', { reason: 'geo_not_configured' });
    if (!trip.settings.allowExternalGeo || !geo.enabled) {
      fail(403, 'the trip keeps its places to itself', { reason: 'external_geo_disabled' });
    }
  }

  async createTrip(workspaceId: string, draft: TripDraft): Promise<Container> {
    await this.#gate();
    checkWorkspace(this.#world, this.#userId, workspaceId);
    const now = this.#world.now();
    const trip: Container = {
      ...createBoard(),
      id: this.#world.newId(),
      workspaceId,
      kind: 'trip',
      createdBy: this.#userId,
      modifiedBy: this.#userId,
      visibility: this.#personal(workspaceId) ? 'private' : draft.visibility,
      minimumRole: 'editor',
      title: draft.title,
      description: '',
      icon: draft.icon ?? '',
      cardProperties: [],
      createdAt: now,
      updatedAt: now,
    };
    this.#world.containers.set(trip.id, trip);
    this.#world.members.set(trip.id, [memberOf(trip.id, this.#userId, 'admin')]);
    this.#world.trips.set(trip.id, emptyTrip(trip.id, now, this.#personal(workspaceId)));
    this.#world.tellContainer(trip.id, { kind: 'container', container: copy(trip) });
    this.#world.tellUsers([this.#userId], { kind: 'container', container: copy(trip) });
    fileAsNew(this.#world, this.#userId, trip);
    return copy(trip);
  }

  async importXlsx(workspaceId: string, file: File, title: string) {
    const name = title.trim() || file.name.replace(/\.xlsx$/i, '');
    const container = await this.createTrip(workspaceId, { title: name, visibility: 'open' });
    const counts = {
      stops: 0,
      bookings: 0,
      travelers: 0,
      expenses: 0,
      packingItems: 0,
      tasks: 0,
      contacts: 0,
      wishlist: 0,
    };
    return { container, counts, warnings: ['workbook_not_read_in_memory'] };
  }

  async snapshot(workspaceId: string, tripId: string): Promise<TripSnapshot> {
    await this.#gate();
    const { container, trip } = this.#read(workspaceId, tripId);
    return snapshotOf(container, trip, this.#geoStatus(trip.settings));
  }

  async putSettings(workspaceId: string, tripId: string, update: TripSettingsUpdate) {
    await this.#gate();
    const trip = this.#write(workspaceId, tripId);
    trip.settings = { ...patched(trip.settings, update), updatedAt: this.#world.now() };
    this.#told(tripId, 'settings');
    return structuredClone(trip.settings);
  }

  #rows<L extends TripListName>(trip: MemoryTripData, list: L): TripLists[L]['row'][] {
    return trip[list];
  }

  async add<L extends TripListName>(
    workspaceId: string,
    tripId: string,
    list: L,
    draft: TripLists[L]['draft'],
  ): Promise<TripLists[L]['row']> {
    await this.#gate();
    const trip = this.#write(workspaceId, tripId);
    const rows = this.#rows(trip, list);
    const ids = { id: this.#world.newId(), containerId: tripId, now: this.#world.now() };
    const row = newRow(list, draft, rows, ids);
    rows.push(row);
    this.#told(tripId, list);
    return structuredClone(row);
  }

  async patch<L extends TripListName>(
    workspaceId: string,
    tripId: string,
    list: L,
    id: string,
    patch: TripLists[L]['patch'],
  ): Promise<TripLists[L]['row']> {
    await this.#gate();
    const rows = this.#rows(this.#write(workspaceId, tripId), list);
    const at = rows.findIndex((row) => row.id === id);
    const row = rows[at];
    if (!row) fail(404, `no such row of ${list}`);
    const next = { ...patched(row, patch), updatedAt: this.#world.now() };
    rows[at] = next;
    this.#told(tripId, list);
    return structuredClone(next);
  }

  async remove(workspaceId: string, tripId: string, list: TripListName, id: string) {
    await this.#gate();
    const rows = this.#rows(this.#write(workspaceId, tripId), list);
    const at = rows.findIndex((row) => row.id === id);
    if (at === -1) fail(404, `no such row of ${list}`);
    rows.splice(at, 1);
    this.#told(tripId, list);
  }

  async shiftDay(
    workspaceId: string,
    tripId: string,
    dayDate: string,
    fromStopId: string,
    delta: number,
  ) {
    await this.#gate();
    const trip = this.#write(workspaceId, tripId);
    const day = snapshotOf(
      this.#read(workspaceId, tripId).container,
      trip,
      this.#geoStatus(trip.settings),
    ).stops.filter((stop) => stop.dayDate === dayDate);
    const plan = planDayShift(day, fromStopId, delta);
    if (!plan.ok && plan.reason === 'stop_not_found') fail(404, 'no such stop on that day');
    if (!plan.ok)
      fail(409, `${plan.title} would cross midnight`, { reason: 'shift_crosses_midnight' });
    for (const update of plan.updates) {
      const at = trip.stops.findIndex((stop) => stop.id === update.stopId);
      const stop = trip.stops[at];
      if (stop) trip.stops[at] = { ...stop, ...update, updatedAt: this.#world.now() };
    }
    this.#told(tripId, 'stops');
    const after = snapshotOf(
      this.#read(workspaceId, tripId).container,
      trip,
      this.#geoStatus(trip.settings),
    );
    return {
      dayDate,
      shiftedCount: plan.updates.length,
      stops: after.stops.filter((stop) => stop.dayDate === dayDate),
    };
  }

  async promote(
    workspaceId: string,
    tripId: string,
    itemId: string,
    ask: TripWishlistPromoteRequest,
  ) {
    await this.#gate();
    const trip = this.#write(workspaceId, tripId);
    const item = trip.wishlist.find((one) => one.id === itemId);
    if (!item) fail(404, 'no such Plan B place');
    const ids = { id: this.#world.newId(), containerId: tripId, now: this.#world.now() };
    const day = trip.stops.filter((stop) => stop.dayDate === ask.dayDate);
    const stop = newRow(
      'stops',
      {
        dayDate: ask.dayDate,
        title: item.title,
        arriveTime: ask.arriveTime ?? null,
        departTime: ask.departTime ?? null,
        lat: item.lat ?? null,
        lng: item.lng ?? null,
        countryCode: item.countryCode ?? null,
        googlePlaceId: item.googlePlaceId ?? null,
        formattedAddress: item.formattedAddress ?? '',
        mapsUrl: item.mapsUrl,
        tipsNote: item.notes,
        ...(ask.sortOrder === undefined || ask.sortOrder === null
          ? {}
          : { sortOrder: ask.sortOrder }),
      },
      day,
      ids,
    );
    trip.stops.push(stop);
    trip.wishlist = trip.wishlist.filter((one) => one.id !== itemId);
    this.#told(tripId, 'stops');
    return structuredClone(stop);
  }

  async demote(workspaceId: string, tripId: string, stopId: string, ask: TripStopDemoteRequest) {
    await this.#gate();
    const trip = this.#write(workspaceId, tripId);
    const stop = trip.stops.find((one) => one.id === stopId);
    if (!stop) fail(404, 'no such stop');
    const ids = { id: this.#world.newId(), containerId: tripId, now: this.#world.now() };
    const item = newRow(
      'wishlist',
      {
        title: stop.title,
        category: ask.category ?? 'other',
        region: ask.region ?? '',
        lat: stop.lat ?? null,
        lng: stop.lng ?? null,
        countryCode: stop.countryCode ?? null,
        googlePlaceId: stop.googlePlaceId ?? null,
        formattedAddress: stop.formattedAddress || null,
        mapsUrl: stop.mapsUrl,
        notes: stop.tipsNote,
      },
      trip.wishlist,
      ids,
    );
    trip.wishlist.push(item);
    trip.stops = trip.stops.filter((one) => one.id !== stopId);
    this.#told(tripId, 'wishlist');
    return structuredClone(item);
  }

  async settlement(workspaceId: string, tripId: string) {
    return (await this.snapshot(workspaceId, tripId)).settlement;
  }

  async exportFile(
    workspaceId: string,
    tripId: string,
    format: TripExportFormat,
  ): Promise<DownloadedFile> {
    const read = await this.snapshot(workspaceId, tripId);
    const type = {
      gpx: 'application/gpx+xml',
      geojson: 'application/geo+json',
      ics: 'text/calendar',
    }[format];
    return {
      bytes: new Blob([exportText(read, format)], { type }),
      name: `${read.container.title || 'trip'}.${format}`,
    };
  }

  async searchPlaces(
    workspaceId: string,
    tripId: string,
    query: string,
  ): Promise<TripPlaceCandidate[]> {
    await this.#gate();
    this.#geoAllowed(workspaceId, tripId);
    const text = query.trim();
    if (!text) return [];
    // Made-up places near a made-up centre, the same for the same words.
    let seed = 0;
    for (const char of text) seed = (seed * 31 + (char.codePointAt(0) ?? 0)) % 10_007;
    return [0, 1, 2].map((i) => ({
      googlePlaceId: `memory-place-${seed}-${i}`,
      title: i === 0 ? text : `${text} ${i + 1}`,
      formattedAddress: `${text} · ${i + 1}`,
      lat: 37.5 + ((seed + i * 97) % 200) / 1000,
      lng: 127 + ((seed * 7 + i * 53) % 200) / 1000,
      countryCode: 'KR',
      ianaTz: 'Asia/Seoul',
      openHours: '09:00-18:00',
    }));
  }

  async computeRoute(
    workspaceId: string,
    tripId: string,
    origin: { lat: number; lng: number },
    destination: { lat: number; lng: number },
    transitMode: TripTransitMode,
  ) {
    await this.#gate();
    const { trip } = this.#read(workspaceId, tripId);
    const estimate = estimateRoute(origin, destination, transitMode);
    if (!this.#geoStatus(trip.settings).externalGeoAllowed) return estimate;
    return {
      ...estimate,
      source: 'google_routes' as const,
      routePolyline: encodePolyline(geodesicPoints(origin, destination, 12)),
    };
  }

  async parseLocation(_workspaceId: string, _tripId: string, text: string) {
    await this.#gate();
    const found = parseLocationText(text);
    if (!found) fail(400, 'no place in the text', { field: 'text' });
    return found;
  }

  async staticMap(workspaceId: string, tripId: string, _ask: StaticMapAsk): Promise<Blob> {
    await this.#gate();
    this.#geoAllowed(workspaceId, tripId);
    return fail(503, 'the map service did not answer', { reason: 'geo_unavailable' });
  }
}
