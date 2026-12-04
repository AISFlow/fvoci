/**
 * The records of a trip as the server's contract has them (`Trip*` schemas of
 * `contracts/openapi.json`): its stops, bookings, travelers, expenses, lists,
 * settings and daily rollups. Written out here, in the lowest layer, so that the
 * pure planning code below the stores can use them; `api/trips.ts` checks each
 * against the generated contract, so they cannot drift.
 *
 * Dates are `YYYY-MM-DD`, clocks `HH:MM`, and a booking's `startAt`/`endAt`
 * either of those joined by `T`: wall-clock text of the place, never instants.
 */
import type { Container } from './wire.ts';

export type TripTransitMode = 'drive' | 'walk' | 'transit' | 'flight' | 'ferry' | 'none';

export type TripBookingKind = 'flight' | 'rental_car' | 'lodging' | 'transit_or_pass';

export type TripExpenseCategory =
  'lodging' | 'transport' | 'food' | 'tickets' | 'shopping' | 'insurance' | 'other';

export type TripExpenseSplitMode = 'all_active_on_date' | 'equal_selected' | 'exact_amounts';

export type TripPackingScope = 'shared' | 'personal';

export type TripWishlistCategory = 'restaurant' | 'attraction' | 'indoor_backup' | 'cafe' | 'other';

export type GeoKeySource = 'org' | 'operator' | 'none';

export type TripRouteSource = 'google_routes' | 'haversine_estimate';

export type TripLocationSource =
  'google_maps_url' | 'apple_maps_url' | 'decimal_coords' | 'dms_coords';

export interface GeoPoint {
  lat: number;
  lng: number;
}

export interface TripStop {
  arriveTime?: string | null;
  containerId: string;
  countryCode?: string | null;
  createdAt: number;
  dayDate: string;
  departTime?: string | null;
  distanceKm?: number | null;
  elevationM?: number | null;
  fileIds: string[];
  formattedAddress: string;
  gasNote: string;
  googlePlaceId?: string | null;
  hoursOrReservationWarning?: string | null;
  ianaTz?: string | null;
  id: string;
  lat?: number | null;
  lng?: number | null;
  mapsUrl: string;
  mealNote: string;
  openHours: string;
  parking: string;
  placeName: string;
  reservationTime?: string | null;
  routePolyline?: string | null;
  routeText: string;
  sortOrder: number;
  stayMinutes?: number | null;
  tipsNote: string;
  title: string;
  transitConflictMinutes?: number | null;
  transitMapsUrl: string;
  transitMinutes?: number | null;
  transitMode: TripTransitMode;
  updatedAt: number;
  weatherNote: string;
  weatherUrl: string;
}

export interface TripBooking {
  baggageNote: string;
  bookingKind: TripBookingKind;
  codeOrFlightNo: string;
  confirmationNo: string;
  containerId: string;
  countryCode?: string | null;
  createdAt: number;
  currency: string;
  destinationOrAddress: string;
  endAt: string;
  fileIds: string[];
  freeCancelUntil?: string | null;
  googlePlaceId?: string | null;
  guestsOrDrivers: string;
  id: string;
  lat?: number | null;
  lng?: number | null;
  originOrRegion: string;
  policyNote: string;
  provider: string;
  sortOrder: number;
  startAt: string;
  terminalOrRoom: string;
  totalCostMinor?: number | null;
  updatedAt: number;
}

export interface TripTraveler {
  activeFrom?: string | null;
  activeUntil?: string | null;
  containerId: string;
  createdAt: number;
  id: string;
  name: string;
  role: string;
  sortOrder: number;
  updatedAt: number;
  userId?: string | null;
}

export interface TripExpense {
  amountMinor: number;
  category: TripExpenseCategory;
  containerId: string;
  createdAt: number;
  currency: string;
  expenseDate: string;
  fileIds: string[];
  id: string;
  notes: string;
  paidByTravelerId?: string | null;
  splitMode: TripExpenseSplitMode;
  splits: TripExpenseSplit[];
  title: string;
  updatedAt: number;
}

export interface TripExpenseSplit {
  shareMinor: number;
  travelerId: string;
  weight: number;
}

export interface TripSettlementSummary {
  homeCurrency: string;
  totalHomeMinor: number;
  totalsByCategory: TripCategoryTotal[];
  totalsByCurrency: TripCurrencyTotal[];
  totalsByDay: TripDayExpenseTotal[];
  transfers: TripSettlementTransfer[];
  travelerBalances: TripTravelerBalance[];
  unassignedExpenseIds: string[];
  unassignedHomeMinor: number;
  unmappedCurrencies: string[];
}

export interface TripCurrencyTotal {
  amountMinor: number;
  currency: string;
  homeMinor: number;
}

export interface TripCategoryTotal {
  category: TripExpenseCategory;
  homeMinor: number;
}

export interface TripDayExpenseTotal {
  activeTravelerCount: number;
  dayDate: string;
  homeMinor: number;
}

export interface TripTravelerBalance {
  netHomeMinor: number;
  owedHomeMinor: number;
  paidHomeMinor: number;
  travelerId: string;
  travelerName: string;
}

export interface TripSettlementTransfer {
  amountHomeMinor: number;
  fromTravelerId: string;
  fromTravelerName: string;
  toTravelerId: string;
  toTravelerName: string;
}

export interface TripPackingItem {
  assigneeTravelerId?: string | null;
  category: string;
  containerId: string;
  createdAt: number;
  id: string;
  notes: string;
  packed: boolean;
  quantity: number;
  scope: TripPackingScope;
  sortOrder: number;
  title: string;
  updatedAt: number;
}

export interface TripTask {
  assigneeTravelerId?: string | null;
  category: string;
  containerId: string;
  createdAt: number;
  done: boolean;
  dueDate?: string | null;
  id: string;
  notes: string;
  sortOrder: number;
  title: string;
  updatedAt: number;
}

export interface TripContact {
  address: string;
  containerId: string;
  createdAt: number;
  email: string;
  id: string;
  name: string;
  needsInput: boolean;
  notes: string;
  phone: string;
  roleOrLabel: string;
  sortOrder: number;
  updatedAt: number;
}

export interface TripWishlistItem {
  category: TripWishlistCategory;
  containerId: string;
  countryCode?: string | null;
  createdAt: number;
  formattedAddress?: string | null;
  googlePlaceId?: string | null;
  id: string;
  lat?: number | null;
  lng?: number | null;
  mapsUrl: string;
  notes: string;
  region: string;
  sortOrder: number;
  title: string;
  updatedAt: number;
}

export interface TripSettings {
  allowExternalGeo: boolean;
  containerId: string;
  defaultTripCurrency: string;
  endDate?: string | null;
  exchangeRates: Record<string, number>;
  homeCurrency: string;
  principles: string[];
  shareHideExpenses: boolean;
  shareHideSensitiveNotes: boolean;
  startDate?: string | null;
  updatedAt: number;
}

export interface TripDaySummary {
  dayDate: string;
  dayNumber: number;
  firstStart?: string | null;
  fuelRecommended: boolean;
  lastEnd?: string | null;
  lodgingTitle?: string | null;
  longDriveDay: boolean;
  multiStopMapsUrl?: string | null;
  stopCount: number;
  timezoneShiftLabel?: string | null;
  totalDistanceKm: number;
  totalStayMinutes: number;
  totalTransitMinutes: number;
}

export interface TripGeoStatus {
  effectiveSource: GeoKeySource;
  externalGeoAllowed: boolean;
  operatorKeyAvailable: boolean;
}

export interface TripSnapshot {
  bookings: TripBooking[];
  contacts: TripContact[];
  container: Container;
  days: TripDaySummary[];
  expenses: TripExpense[];
  geoStatus: TripGeoStatus;
  packingItems: TripPackingItem[];
  settings: TripSettings;
  settlement: TripSettlementSummary;
  stops: TripStop[];
  tasks: TripTask[];
  travelers: TripTraveler[];
  wishlist: TripWishlistItem[];
}

export interface SharedTripSnapshot {
  bookings: TripBooking[];
  contacts: TripContact[];
  container: Container;
  days: TripDaySummary[];
  expenses: TripExpense[];
  packingItems: TripPackingItem[];
  settings: TripSettings;
  settlement?: TripSettlementSummary | null;
  stops: TripStop[];
  tasks: TripTask[];
  travelers: TripTraveler[];
  wishlist: TripWishlistItem[];
}

export interface TripParsedLocation {
  label?: string | null;
  lat: number;
  lng: number;
  source: TripLocationSource;
}

export interface TripPlaceCandidate {
  countryCode?: string | null;
  formattedAddress: string;
  googlePlaceId: string;
  ianaTz?: string | null;
  lat: number;
  lng: number;
  openHours?: string | null;
  title: string;
}

export interface TripComputeRouteResponse {
  distanceKm: number;
  routePolyline?: string | null;
  source: TripRouteSource;
  transitMinutes: number;
}

export interface TripDayShiftResult {
  dayDate: string;
  shiftedCount: number;
  stops: TripStop[];
}
