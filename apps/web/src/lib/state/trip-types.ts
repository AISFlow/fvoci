/**
 * A trip's part of the data boundary: the snapshot of its four tabs, the rows
 * of its lists, its settings, its geo helpers and its files for offline use.
 * Loaded on demand (`Backend.trips`): the code of a trip is fetched the first
 * time one is opened, so the app without trips carries none of it.
 */
import type {
  NewTripBooking,
  NewTripContact,
  NewTripExpense,
  NewTripPackingItem,
  NewTripStop,
  NewTripTask,
  NewTripTraveler,
  NewTripWishlistItem,
  TripBookingPatch,
  TripContactPatch,
  TripExpensePatch,
  TripImportCounts,
  TripPackingItemPatch,
  TripSettingsUpdate,
  TripStopDemoteRequest,
  TripStopPatch,
  TripTaskPatch,
  TripTravelerPatch,
  TripWishlistItemPatch,
  TripWishlistPromoteRequest,
} from '../logic/trip-inputs.ts';
import type {
  GeoKeySource,
  SharedTripSnapshot,
  TripBooking,
  TripComputeRouteResponse,
  TripContact,
  TripDayShiftResult,
  TripExpense,
  TripPackingItem,
  TripParsedLocation,
  TripPlaceCandidate,
  TripSettings,
  TripSettlementSummary,
  TripSnapshot,
  TripStop,
  TripTask,
  TripTransitMode,
  TripTraveler,
  TripWishlistItem,
} from '../logic/trip-wire.ts';
import type { Container, ContainerVisibility } from '../logic/wire.ts';

import type { DownloadedFile } from './backend-model.ts';

export type * from '../logic/trip-wire.ts';
export type * from '../logic/trip-inputs.ts';

/** The lists of a trip, by the name of their path, with what each row, new row and change is. */
export interface TripLists {
  stops: { row: TripStop; draft: NewTripStop; patch: TripStopPatch };
  bookings: { row: TripBooking; draft: NewTripBooking; patch: TripBookingPatch };
  travelers: { row: TripTraveler; draft: NewTripTraveler; patch: TripTravelerPatch };
  expenses: { row: TripExpense; draft: NewTripExpense; patch: TripExpensePatch };
  packing: { row: TripPackingItem; draft: NewTripPackingItem; patch: TripPackingItemPatch };
  tasks: { row: TripTask; draft: NewTripTask; patch: TripTaskPatch };
  contacts: { row: TripContact; draft: NewTripContact; patch: TripContactPatch };
  wishlist: { row: TripWishlistItem; draft: NewTripWishlistItem; patch: TripWishlistItemPatch };
}
export type TripListName = keyof TripLists;

/** A new trip: its title (empty: untitled) and, in a shared space, who finds it. */
export interface TripDraft {
  title: string;
  visibility: ContainerVisibility;
  icon?: string;
}

export interface TripImport {
  container: Container;
  counts: TripImportCounts;
  warnings: string[];
}

export type TripExportFormat = 'gpx' | 'geojson' | 'ics';

export interface StaticMapAsk {
  day?: string | undefined;
  width: number;
  height: number;
}

/** What one trip asks of its backend, every call under the trip's workspace. */
export interface Trips {
  createTrip(workspaceId: string, draft: TripDraft): Promise<Container>;
  /** Makes a trip of a `.xlsx` workbook (the trip sheet's columns); the reader its admin. */
  importXlsx(workspaceId: string, file: File, title: string): Promise<TripImport>;
  snapshot(workspaceId: string, tripId: string, signal?: AbortSignal): Promise<TripSnapshot>;
  putSettings(
    workspaceId: string,
    tripId: string,
    update: TripSettingsUpdate,
  ): Promise<TripSettings>;
  add<L extends TripListName>(
    workspaceId: string,
    tripId: string,
    list: L,
    draft: TripLists[L]['draft'],
  ): Promise<TripLists[L]['row']>;
  patch<L extends TripListName>(
    workspaceId: string,
    tripId: string,
    list: L,
    id: string,
    patch: TripLists[L]['patch'],
  ): Promise<TripLists[L]['row']>;
  remove(workspaceId: string, tripId: string, list: TripListName, id: string): Promise<void>;
  /** Moves the stop and those after it on its day by `deltaMinutes`, all or none. */
  shiftDay(
    workspaceId: string,
    tripId: string,
    dayDate: string,
    fromStopId: string,
    deltaMinutes: number,
  ): Promise<TripDayShiftResult>;
  /** Puts a Plan B place on a day: a stop made of it, the item gone from the list. */
  promote(
    workspaceId: string,
    tripId: string,
    itemId: string,
    ask: TripWishlistPromoteRequest,
  ): Promise<TripStop>;
  /** Takes a stop off its day into Plan B. */
  demote(
    workspaceId: string,
    tripId: string,
    stopId: string,
    ask: TripStopDemoteRequest,
  ): Promise<TripWishlistItem>;
  settlement(workspaceId: string, tripId: string): Promise<TripSettlementSummary>;
  exportFile(
    workspaceId: string,
    tripId: string,
    format: TripExportFormat,
  ): Promise<DownloadedFile>;
  /** Places by name through the server's map service (only where the trip allows it). */
  searchPlaces(
    workspaceId: string,
    tripId: string,
    query: string,
    signal?: AbortSignal,
  ): Promise<TripPlaceCandidate[]>;
  computeRoute(
    workspaceId: string,
    tripId: string,
    origin: { lat: number; lng: number },
    destination: { lat: number; lng: number },
    transitMode: TripTransitMode,
  ): Promise<TripComputeRouteResponse>;
  parseLocation(workspaceId: string, tripId: string, text: string): Promise<TripParsedLocation>;
  /** A picture of the day's places from the server's map service (PNG), for behind the route. */
  staticMap(
    workspaceId: string,
    tripId: string,
    ask: StaticMapAsk,
    signal?: AbortSignal,
  ): Promise<Blob>;
}

/** What a trip's public link reads. */
export interface TripsOfBackend {
  /**
   * The trips of the workspace the reader can read, listed with its boards
   * (`modulesOf`): with the app's own code, as a board's list is, so that the
   * sidebar has them before any trip is opened.
   */
  readonly tripList?: (workspaceId: string) => Promise<Container[]>;
  /** The trips' calls, fetched with their code the first time a trip is opened. */
  readonly trips?: () => Promise<Trips>;
  /** The trip of a public link, for a reader by the link (`SharedBackend`). */
  readonly sharedTrip?: (signal?: AbortSignal) => Promise<SharedTripSnapshot>;
}

/** The organization's map service: its own Google key and whether its members may use one. */
export interface OrgGeoSettings {
  enabled: boolean;
  hasOrgApiKey: boolean;
  /** The last characters of the stored key (`…abcd`), never the key. */
  keyHint: string;
  operatorKeyAvailable: boolean;
  effectiveSource: GeoKeySource;
  updatedAt: number;
}

export interface OrgGeoChange {
  enabled: boolean;
  apiKey?: string;
  clearApiKey?: boolean;
}

export interface OrgGeo {
  settings(orgId: string): Promise<OrgGeoSettings>;
  save(orgId: string, change: OrgGeoChange): Promise<OrgGeoSettings>;
  remove(orgId: string): Promise<OrgGeoSettings>;
}
