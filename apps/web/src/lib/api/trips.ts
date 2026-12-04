/**
 * A trip on the server: the operations under `/w/{workspaceId}/trips` of the
 * contract (`getTrip`, the lists' `create*`/`patch*`/`delete*`, `shiftTripDay`,
 * `putTripSettings`, the exports, the geo proxy and `importTripXlsx`). Fetched
 * as its own chunk the first time a trip is opened (`ServerRequests.trips`).
 *
 * The records are passed through as the contract has them; the assignments
 * typed both ways below keep `logic/trip-wire.ts` from drifting from it.
 */
import type { TripListName, TripLists, TripSnapshot, Trips } from '../state/trip-types.ts';
import type { DownloadedFile } from '../state/backend-model.ts';

import { containerOf, type Schemas } from './convert.ts';
import { downloadWithProgress } from './download.ts';
import type { Http, RequestOptions } from './http.ts';
import { underWorkspace } from './requests.ts';

/** Fails to compile where the web's record and the contract's differ. */
type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false;
type All<T extends readonly true[]> = T;
export type TripTypesAgree = All<
  [
    Same<TripLists['stops']['row'], Schemas['TripStop']>,
    Same<TripLists['bookings']['row'], Schemas['TripBooking']>,
    Same<TripLists['travelers']['row'], Schemas['TripTraveler']>,
    Same<TripLists['expenses']['row'], Schemas['TripExpense']>,
    Same<TripLists['packing']['row'], Schemas['TripPackingItem']>,
    Same<TripLists['tasks']['row'], Schemas['TripTask']>,
    Same<TripLists['contacts']['row'], Schemas['TripContact']>,
    Same<TripLists['wishlist']['row'], Schemas['TripWishlistItem']>,
    Same<TripLists['stops']['patch'], Schemas['TripStopPatch']>,
    Same<TripLists['expenses']['draft'], Schemas['NewTripExpense']>,
    Same<Omit<TripSnapshot, 'container'>, Omit<Schemas['TripSnapshot'], 'container'>>,
  ]
>;

const LIST_PATHS = {
  stops: ['/trips/{tripId}/stops', '/trips/{tripId}/stops/{stopId}', 'stopId'],
  bookings: ['/trips/{tripId}/bookings', '/trips/{tripId}/bookings/{bookingId}', 'bookingId'],
  travelers: ['/trips/{tripId}/travelers', '/trips/{tripId}/travelers/{travelerId}', 'travelerId'],
  expenses: ['/trips/{tripId}/expenses', '/trips/{tripId}/expenses/{expenseId}', 'expenseId'],
  packing: ['/trips/{tripId}/packing', '/trips/{tripId}/packing/{itemId}', 'itemId'],
  tasks: ['/trips/{tripId}/tasks', '/trips/{tripId}/tasks/{taskId}', 'taskId'],
  contacts: ['/trips/{tripId}/contacts', '/trips/{tripId}/contacts/{contactId}', 'contactId'],
  wishlist: ['/trips/{tripId}/wishlist', '/trips/{tripId}/wishlist/{itemId}', 'itemId'],
} as const satisfies Record<TripListName, readonly [string, string, string]>;

export class ServerTrips implements Trips {
  readonly #http: Http;
  readonly #learn: (containers: readonly Schemas['Container'][]) => void;

  constructor(http: Http, learn: (containers: readonly Schemas['Container'][]) => void) {
    this.#http = http;
    this.#learn = learn;
  }

  #ask<T>(
    path: Parameters<typeof underWorkspace>[0],
    params: Record<string, string>,
    options: RequestOptions = {},
  ): Promise<T> {
    return this.#http.request<T>(underWorkspace(path), params, options);
  }

  async createTrip(workspaceId: string, draft: Parameters<Trips['createTrip']>[1]) {
    const json: Schemas['NewTrip'] = {
      title: draft.title,
      visibility: draft.visibility,
      ...(draft.icon ? { icon: draft.icon } : {}),
    };
    const made = await this.#ask<Schemas['Container']>(
      '/trips',
      { workspaceId },
      { method: 'POST', json },
    );
    this.#learn([made]);
    return containerOf(made);
  }

  async importXlsx(workspaceId: string, file: File, title: string) {
    const form = new FormData();
    form.set('file', file, file.name);
    if (title) form.set('title', title);
    const made = await this.#ask<Schemas['TripImportResult']>(
      '/trips/import-xlsx',
      { workspaceId },
      { method: 'POST', form },
    );
    this.#learn([made.container]);
    return { ...made, container: containerOf(made.container) };
  }

  async snapshot(workspaceId: string, tripId: string, signal?: AbortSignal): Promise<TripSnapshot> {
    const read = await this.#ask<Schemas['TripSnapshot']>(
      '/trips/{tripId}',
      { workspaceId, tripId },
      signal ? { signal } : {},
    );
    this.#learn([read.container]);
    return { ...read, container: containerOf(read.container) };
  }

  putSettings(workspaceId: string, tripId: string, update: Schemas['TripSettingsUpdate']) {
    return this.#ask<Schemas['TripSettings']>(
      '/trips/{tripId}/settings',
      { workspaceId, tripId },
      { method: 'PUT', json: update },
    );
  }

  add<L extends TripListName>(
    workspaceId: string,
    tripId: string,
    list: L,
    draft: TripLists[L]['draft'],
  ): Promise<TripLists[L]['row']> {
    return this.#ask(LIST_PATHS[list][0], { workspaceId, tripId }, { method: 'POST', json: draft });
  }

  patch<L extends TripListName>(
    workspaceId: string,
    tripId: string,
    list: L,
    id: string,
    patch: TripLists[L]['patch'],
  ): Promise<TripLists[L]['row']> {
    const [, path, key] = LIST_PATHS[list];
    return this.#ask(path, { workspaceId, tripId, [key]: id }, { method: 'PATCH', json: patch });
  }

  async remove(workspaceId: string, tripId: string, list: TripListName, id: string) {
    const [, path, key] = LIST_PATHS[list];
    await this.#ask(path, { workspaceId, tripId, [key]: id }, { method: 'DELETE' });
  }

  shiftDay(
    workspaceId: string,
    tripId: string,
    dayDate: string,
    fromStopId: string,
    delta: number,
  ) {
    const json: Schemas['TripDayShiftRequest'] = { fromStopId, deltaMinutes: delta };
    return this.#ask<Schemas['TripDayShiftResult']>(
      '/trips/{tripId}/days/{dayDate}/shift',
      { workspaceId, tripId, dayDate },
      { method: 'POST', json },
    );
  }

  promote(
    workspaceId: string,
    tripId: string,
    itemId: string,
    ask: Schemas['TripWishlistPromoteRequest'],
  ) {
    return this.#ask<Schemas['TripStop']>(
      '/trips/{tripId}/wishlist/{itemId}/promote',
      { workspaceId, tripId, itemId },
      { method: 'POST', json: ask },
    );
  }

  demote(
    workspaceId: string,
    tripId: string,
    stopId: string,
    ask: Schemas['TripStopDemoteRequest'],
  ) {
    return this.#ask<Schemas['TripWishlistItem']>(
      '/trips/{tripId}/stops/{stopId}/demote',
      { workspaceId, tripId, stopId },
      { method: 'POST', json: ask },
    );
  }

  settlement(workspaceId: string, tripId: string) {
    return this.#ask<Schemas['TripSettlementSummary']>('/trips/{tripId}/settlement', {
      workspaceId,
      tripId,
    });
  }

  exportFile(
    workspaceId: string,
    tripId: string,
    format: 'gpx' | 'geojson' | 'ics',
  ): Promise<DownloadedFile> {
    const path = {
      gpx: underWorkspace('/trips/{tripId}/export.gpx'),
      geojson: underWorkspace('/trips/{tripId}/export.geojson'),
      ics: underWorkspace('/trips/{tripId}/export.ics'),
    }[format];
    return downloadWithProgress(this.#http, path, { workspaceId, tripId }, `trip.${format}`);
  }

  async searchPlaces(workspaceId: string, tripId: string, query: string, signal?: AbortSignal) {
    const json: Schemas['TripPlacesSearchRequest'] = { query };
    const found = await this.#ask<Schemas['TripPlacesSearchResponse']>(
      '/trips/{tripId}/geo/places-search',
      { workspaceId, tripId },
      { method: 'POST', json, ...(signal ? { signal } : {}) },
    );
    return found.places;
  }

  computeRoute(
    workspaceId: string,
    tripId: string,
    origin: Schemas['GeoPoint'],
    destination: Schemas['GeoPoint'],
    transitMode: Schemas['TripTransitMode'],
  ) {
    const json: Schemas['TripComputeRouteRequest'] = { origin, destination, transitMode };
    return this.#ask<Schemas['TripComputeRouteResponse']>(
      '/trips/{tripId}/geo/compute-route',
      { workspaceId, tripId },
      { method: 'POST', json },
    );
  }

  parseLocation(workspaceId: string, tripId: string, text: string) {
    const json: Schemas['TripLocationParseRequest'] = { text };
    return this.#ask<Schemas['TripParsedLocation']>(
      '/trips/{tripId}/geo/parse-location',
      { workspaceId, tripId },
      { method: 'POST', json },
    );
  }

  staticMap(
    workspaceId: string,
    tripId: string,
    ask: { day?: string | undefined; width: number; height: number },
    signal?: AbortSignal,
  ): Promise<Blob> {
    return this.#http.bytes(
      underWorkspace('/trips/{tripId}/geo/static-map'),
      { workspaceId, tripId },
      { day: ask.day, width: Math.round(ask.width), height: Math.round(ask.height) },
      signal,
    );
  }
}
