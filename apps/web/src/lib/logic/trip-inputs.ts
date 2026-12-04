/**
 * What is sent to the server to make or change a part of a trip (`NewTrip*`,
 * `Trip*Patch` and the like of the contract). In a patch an absent field is
 * left as it is and `null` clears it.
 */
import type {
  TripBookingKind,
  TripExpenseCategory,
  TripExpenseSplitMode,
  TripPackingScope,
  TripTransitMode,
  TripWishlistCategory,
} from './trip-wire.ts';

export interface NewTripStop {
  arriveTime?: string | null;
  countryCode?: string | null;
  dayDate: string;
  departTime?: string | null;
  distanceKm?: number | null;
  elevationM?: number | null;
  fileIds?: string[];
  formattedAddress?: string;
  gasNote?: string;
  googlePlaceId?: string | null;
  ianaTz?: string | null;
  lat?: number | null;
  lng?: number | null;
  mapsUrl?: string;
  mealNote?: string;
  openHours?: string;
  parking?: string;
  placeName?: string;
  reservationTime?: string | null;
  routePolyline?: string | null;
  routeText?: string;
  sortOrder?: number | null;
  tipsNote?: string;
  title: string;
  transitMapsUrl?: string;
  transitMinutes?: number | null;
  transitMode?: TripTransitMode;
  weatherNote?: string;
  weatherUrl?: string;
}

export interface TripStopPatch {
  arriveTime?: string | null;
  countryCode?: string | null;
  dayDate?: string | null;
  departTime?: string | null;
  distanceKm?: number | null;
  elevationM?: number | null;
  fileIds?: string[] | null;
  formattedAddress?: string | null;
  gasNote?: string | null;
  googlePlaceId?: string | null;
  ianaTz?: string | null;
  lat?: number | null;
  lng?: number | null;
  mapsUrl?: string | null;
  mealNote?: string | null;
  openHours?: string | null;
  parking?: string | null;
  placeName?: string | null;
  reservationTime?: string | null;
  routePolyline?: string | null;
  routeText?: string | null;
  sortOrder?: number | null;
  tipsNote?: string | null;
  title?: string | null;
  transitMapsUrl?: string | null;
  transitMinutes?: number | null;
  transitMode?: TripTransitMode | null;
  weatherNote?: string | null;
  weatherUrl?: string | null;
}

export interface NewTripBooking {
  baggageNote?: string;
  bookingKind: TripBookingKind;
  codeOrFlightNo?: string;
  confirmationNo?: string;
  countryCode?: string | null;
  currency?: string;
  destinationOrAddress?: string;
  endAt?: string;
  fileIds?: string[];
  freeCancelUntil?: string | null;
  googlePlaceId?: string | null;
  guestsOrDrivers?: string;
  lat?: number | null;
  lng?: number | null;
  originOrRegion?: string;
  policyNote?: string;
  provider: string;
  sortOrder?: number | null;
  startAt?: string;
  terminalOrRoom?: string;
  totalCostMinor?: number | null;
}

export interface TripBookingPatch {
  baggageNote?: string | null;
  bookingKind?: TripBookingKind | null;
  codeOrFlightNo?: string | null;
  confirmationNo?: string | null;
  countryCode?: string | null;
  currency?: string | null;
  destinationOrAddress?: string | null;
  endAt?: string | null;
  fileIds?: string[] | null;
  freeCancelUntil?: string | null;
  googlePlaceId?: string | null;
  guestsOrDrivers?: string | null;
  lat?: number | null;
  lng?: number | null;
  originOrRegion?: string | null;
  policyNote?: string | null;
  provider?: string | null;
  sortOrder?: number | null;
  startAt?: string | null;
  terminalOrRoom?: string | null;
  totalCostMinor?: number | null;
}

export interface NewTripTraveler {
  activeFrom?: string | null;
  activeUntil?: string | null;
  name: string;
  role?: string;
  sortOrder?: number;
  userId?: string | null;
}

export interface TripTravelerPatch {
  activeFrom?: string | null;
  activeUntil?: string | null;
  name?: string | null;
  role?: string | null;
  sortOrder?: number | null;
  userId?: string | null;
}

export interface NewTripExpense {
  amountMinor: number;
  category?: TripExpenseCategory;
  currency: string;
  expenseDate: string;
  fileIds?: string[];
  notes?: string;
  paidByTravelerId?: string | null;
  splitMode?: TripExpenseSplitMode;
  splits?: TripExpenseSplitInput[];
  title: string;
}

export interface TripExpensePatch {
  amountMinor?: number | null;
  category?: TripExpenseCategory | null;
  currency?: string | null;
  expenseDate?: string | null;
  fileIds?: string[] | null;
  notes?: string | null;
  paidByTravelerId?: string | null;
  splitMode?: TripExpenseSplitMode | null;
  splits?: TripExpenseSplitInput[] | null;
  title?: string | null;
}

export interface TripExpenseSplitInput {
  shareMinor?: number;
  travelerId: string;
  weight?: number;
}

export interface NewTripPackingItem {
  assigneeTravelerId?: string | null;
  category?: string;
  notes?: string;
  packed?: boolean;
  quantity?: number;
  scope?: TripPackingScope;
  sortOrder?: number | null;
  title: string;
}

export interface TripPackingItemPatch {
  assigneeTravelerId?: string | null;
  category?: string | null;
  notes?: string | null;
  packed?: boolean | null;
  quantity?: number | null;
  scope?: TripPackingScope | null;
  sortOrder?: number | null;
  title?: string | null;
}

export interface NewTripTask {
  assigneeTravelerId?: string | null;
  category?: string;
  done?: boolean;
  dueDate?: string | null;
  notes?: string;
  sortOrder?: number | null;
  title: string;
}

export interface TripTaskPatch {
  assigneeTravelerId?: string | null;
  category?: string | null;
  done?: boolean | null;
  dueDate?: string | null;
  notes?: string | null;
  sortOrder?: number | null;
  title?: string | null;
}

export interface NewTripContact {
  address?: string;
  email?: string;
  name: string;
  needsInput?: boolean;
  notes?: string;
  phone?: string;
  roleOrLabel?: string;
  sortOrder?: number | null;
}

export interface TripContactPatch {
  address?: string | null;
  email?: string | null;
  name?: string | null;
  needsInput?: boolean | null;
  notes?: string | null;
  phone?: string | null;
  roleOrLabel?: string | null;
  sortOrder?: number | null;
}

export interface NewTripWishlistItem {
  category?: TripWishlistCategory;
  countryCode?: string | null;
  formattedAddress?: string | null;
  googlePlaceId?: string | null;
  lat?: number | null;
  lng?: number | null;
  mapsUrl?: string;
  notes?: string;
  region?: string;
  sortOrder?: number | null;
  title: string;
}

export interface TripWishlistItemPatch {
  category?: TripWishlistCategory | null;
  countryCode?: string | null;
  formattedAddress?: string | null;
  googlePlaceId?: string | null;
  lat?: number | null;
  lng?: number | null;
  mapsUrl?: string | null;
  notes?: string | null;
  region?: string | null;
  sortOrder?: number | null;
  title?: string | null;
}

export interface TripWishlistPromoteRequest {
  arriveTime?: string | null;
  dayDate: string;
  departTime?: string | null;
  sortOrder?: number | null;
}

export interface TripStopDemoteRequest {
  category?: TripWishlistCategory;
  region?: string;
}

export interface TripSettingsUpdate {
  allowExternalGeo?: boolean | null;
  defaultTripCurrency?: string | null;
  endDate?: string | null;
  exchangeRates?: Record<string, number> | null;
  homeCurrency?: string | null;
  principles?: string[] | null;
  shareHideExpenses?: boolean | null;
  shareHideSensitiveNotes?: boolean | null;
  startDate?: string | null;
}

export interface TripImportCounts {
  bookings: number;
  contacts: number;
  expenses: number;
  packingItems: number;
  stops: number;
  tasks: number;
  travelers: number;
  wishlist: number;
}
