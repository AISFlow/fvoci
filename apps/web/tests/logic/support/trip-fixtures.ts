/** Synthetic trip rows for the trip logic tests: every name, place and code here is made up. */
import type {
  TripBooking,
  TripExpense,
  TripStop,
  TripTraveler,
} from '../../../src/lib/logic/trip-wire.ts';

export function stop(fields: Partial<TripStop> & Pick<TripStop, 'id' | 'dayDate'>): TripStop {
  return {
    containerId: 'trip-1',
    createdAt: 0,
    updatedAt: 0,
    fileIds: [],
    formattedAddress: '',
    gasNote: '',
    mapsUrl: '',
    mealNote: '',
    openHours: '',
    parking: '',
    placeName: '',
    routeText: '',
    sortOrder: 10,
    tipsNote: '',
    title: `Stop ${fields.id}`,
    transitMapsUrl: '',
    transitMode: 'drive',
    weatherNote: '',
    weatherUrl: '',
    ...fields,
  };
}

export function booking(
  fields: Partial<TripBooking> & Pick<TripBooking, 'id' | 'bookingKind' | 'startAt' | 'endAt'>,
): TripBooking {
  return {
    baggageNote: '',
    codeOrFlightNo: '',
    confirmationNo: '',
    containerId: 'trip-1',
    createdAt: 0,
    updatedAt: 0,
    currency: 'USD',
    destinationOrAddress: '',
    fileIds: [],
    guestsOrDrivers: '',
    originOrRegion: '',
    policyNote: '',
    provider: `Provider ${fields.id}`,
    sortOrder: 10,
    terminalOrRoom: '',
    ...fields,
  };
}

export function traveler(
  fields: Partial<TripTraveler> & Pick<TripTraveler, 'id' | 'name'>,
): TripTraveler {
  return { containerId: 'trip-1', createdAt: 0, updatedAt: 0, role: '', sortOrder: 10, ...fields };
}

export function expense(
  fields: Partial<TripExpense> & Pick<TripExpense, 'id' | 'amountMinor' | 'currency'>,
): TripExpense {
  return {
    category: 'food',
    containerId: 'trip-1',
    createdAt: 0,
    updatedAt: 0,
    expenseDate: '2031-05-01',
    fileIds: [],
    notes: '',
    splitMode: 'all_active_on_date',
    splits: [],
    title: `Expense ${fields.id}`,
    ...fields,
  };
}
