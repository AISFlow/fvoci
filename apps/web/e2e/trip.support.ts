/**
 * A trip for the browser tests, made in the memory backend through the dev
 * handle and opened as the app's links do: three days from the memory
 * world's today, a flight, a car and a lodging, five stops (one leg 15
 * minutes short), a Plan B, three travelers (one joins on day 2), two
 * expenses, packing and contacts. Every name, place, number and code is made
 * up.
 */
import { expect, type Locator, type Page } from '@playwright/test';

import { openApp } from './shell.support.ts';
import { goInside } from './wiki.support.ts';

export interface SeededTrip {
  workspaceId: string;
  tripId: string;
  /** The memory world's today, the trip's first day. */
  today: string;
  days: [string, string, string];
}

interface TripsApi {
  createTrip(workspaceId: string, draft: object): Promise<{ id: string }>;
  putSettings(workspaceId: string, tripId: string, update: object): Promise<unknown>;
  add(workspaceId: string, tripId: string, list: string, draft: object): Promise<{ id: string }>;
  snapshot(workspaceId: string, tripId: string): Promise<unknown>;
}
interface Dev {
  backend: {
    trips(): Promise<TripsApi>;
    accountToday(): Promise<{ today: string }>;
    myPermissions(id: string): Promise<Record<string, boolean>>;
  };
}

/**
 * Opens the app, makes the trip in the shared workspace, and opens it on `tab`.
 * With `opened`, the app is already open (its memory world kept): the trip is
 * made in the workspace the app goes back to. With `readOnly`, the reader may
 * read the trip and not change it, as a member of the role that only reads.
 */
export async function openSeededTrip(
  page: Page,
  tab = '',
  { opened = false, readOnly = false }: { opened?: boolean; readOnly?: boolean } = {},
): Promise<SeededTrip> {
  if (opened) {
    await goInside(page, '/');
    await expect(page).toHaveURL(/\/w\/[^/]+/);
  } else {
    await openApp(page);
  }
  const workspaceId = new URL(page.url()).pathname.split('/')[2] ?? '';
  const seeded = await page.evaluate(async (ws) => {
    const dev = (window as unknown as { fvociDev: Dev }).fvociDev;
    const { today } = await dev.backend.accountToday();
    const plus = (n: number): string =>
      new Date(Date.parse(`${today}T00:00:00Z`) + n * 86_400_000).toISOString().slice(0, 10);
    const days: [string, string, string] = [today, plus(1), plus(2)];
    const trips = await dev.backend.trips();
    const { id } = await trips.createTrip(ws, {
      title: 'Synthetic Coast Trip',
      visibility: 'open',
    });
    await trips.putSettings(ws, id, {
      startDate: days[0],
      endDate: days[2],
      homeCurrency: 'KRW',
      defaultTripCurrency: 'USD',
      exchangeRates: { USD: 1350 },
    });
    const add = (list: string, draft: object) => trips.add(ws, id, list, draft);
    await add('bookings', {
      bookingKind: 'flight',
      provider: 'Example Air',
      codeOrFlightNo: 'XX123',
      confirmationNo: 'SYN4PN',
      terminalOrRoom: 'T9',
      startAt: `${days[0]}T08:30`,
      endAt: `${days[0]}T10:45`,
      baggageNote: '1 × 23 kg',
    });
    await add('bookings', {
      bookingKind: 'rental_car',
      provider: 'Example Cars',
      originOrRegion: 'Sample Airport desk',
      destinationOrAddress: 'Made-up Harbor desk',
      confirmationNo: 'CAR-0001',
      startAt: `${days[0]}T11:30`,
      endAt: `${days[2]}T17:00`,
    });
    await add('bookings', {
      bookingKind: 'lodging',
      provider: 'Example Inn',
      confirmationNo: 'INN-0042',
      destinationOrAddress: '1 Sample Road',
      lat: 33.489,
      lng: 126.4983,
      startAt: `${days[0]}T15:00`,
      endAt: `${days[2]}T11:00`,
      freeCancelUntil: days[1],
    });
    const stop = (day: string, sortOrder: number, title: string, more: object) =>
      add('stops', { dayDate: day, sortOrder, title, transitMode: 'drive', ...more });
    await stop(days[0], 10, 'Sample Lookout', {
      lat: 33.4588,
      lng: 126.9425,
      arriveTime: '11:50',
      departTime: '13:00',
      countryCode: 'KR',
      parking: 'Lot B behind the kiosk',
      tipsNote: 'Sunrise side is windy',
    });
    await stop(days[0], 20, 'Made-up Harbor', {
      lat: 33.5141,
      lng: 126.5297,
      arriveTime: '13:20',
      transitMinutes: 35,
      distanceKm: 42,
    });
    await stop(days[0], 30, 'Pretend Market', { lat: 33.4996, lng: 126.5312, arriveTime: '16:00' });
    await stop(days[1], 10, 'Fictional Ridge', {
      lat: 33.3617,
      lng: 126.5292,
      arriveTime: '09:00',
      googlePlaceId: 'synthetic-place-ridge',
      formattedAddress: '9 Imaginary Trail',
      ianaTz: 'Asia/Seoul',
    });
    await stop(days[2], 10, 'Imaginary Beach', {
      lat: 33.2442,
      lng: 126.4123,
      arriveTime: '10:00',
    });
    await add('wishlist', { title: 'Hidden Falls', lat: 33.2463, lng: 126.5545 });
    const ari = await add('travelers', { name: 'Ari' });
    const bom = await add('travelers', { name: 'Bom' });
    await add('travelers', { name: 'Cho', activeFrom: days[1] });
    await add('expenses', {
      title: 'Dinner',
      amountMinor: 90_000,
      currency: 'KRW',
      expenseDate: days[0],
      paidByTravelerId: ari.id,
      category: 'food',
    });
    await add('expenses', {
      title: 'Fuel',
      amountMinor: 90_000,
      currency: 'KRW',
      expenseDate: days[1],
      paidByTravelerId: bom.id,
      category: 'transport',
    });
    await add('packing', { title: 'Tent', scope: 'shared', category: 'camp' });
    await add('packing', { title: 'Sunglasses', scope: 'personal', category: 'wear' });
    await add('contacts', { name: 'Example Inn desk', phone: '+82 2-000-0000' });
    await add('contacts', { name: 'Consulate', needsInput: true });
    return { tripId: id, today, days };
  }, workspaceId);
  if (readOnly) {
    await page.evaluate((tripId) => {
      const { backend } = (window as unknown as { fvociDev: Dev }).fvociDev;
      const asked = backend.myPermissions.bind(backend);
      backend.myPermissions = async (id: string) => {
        if (id !== tripId) return asked(id);
        (window as unknown as { readOnlyAsked?: boolean }).readOnlyAsked = true;
        return { ...(await asked(id)), canEdit: false, canShare: false };
      };
    }, seeded.tripId);
  }
  await goInside(page, `/w/${workspaceId}/trips/${seeded.tripId}${tab ? `?tab=${tab}` : ''}`);
  await expect(page.getByTestId('trip-screen')).toBeVisible();
  return { workspaceId, ...seeded };
}

export const tripScreen = (page: Page): Locator => page.getByTestId('trip-screen');
export const stopCard = (page: Page, title: string): Locator =>
  page.getByTestId('trip-stop').filter({ hasText: title });

/** The trip as the memory backend has it now. */
export function snapshotOf<T>(page: Page, trip: SeededTrip): Promise<T> {
  return page.evaluate(
    async ({ workspaceId, tripId }) =>
      (await (window as unknown as { fvociDev: Dev }).fvociDev.backend.trips()).snapshot(
        workspaceId,
        tripId,
      ) as Promise<T>,
    trip,
  );
}

/** Whether anything of the page is wider than the window. */
export function overflowOf(page: Page): Promise<number> {
  return page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
}
