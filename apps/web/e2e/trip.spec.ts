/**
 * A trip, end to end, on the in-memory backend (the shared trip page on
 * answers of its own, as a link reader has no session): made from the window
 * of new things with its four tabs; the plan's sticky days, the banners its
 * bookings put on them, stops apart from the legs between them, a leg too
 * short and the ripple that clears it, order and day changes, the map's pins
 * and the cards selecting each other, a pasted Google Maps link read on the
 * device, the one-line days, Plan B; a voucher in the file viewer; a day
 * shared among those there that day; shared and own packing; the
 * companions' link and their page; a phone's width; and the printed page.
 * Every name, place, number and code is made up.
 */
import { expect, test, type Locator, type Page } from '@playwright/test';

import { openApp, showSidebar, sidebar } from './shell.support.ts';
import { goInside } from './wiki.support.ts';
import {
  openSeededTrip,
  overflowOf,
  snapshotOf,
  stopCard,
  tripScreen,
  type SeededTrip,
} from './trip.support.ts';

test.use({ timezoneId: 'Asia/Seoul', locale: 'en-US' });

interface Row {
  id: string;
  title: string;
  placeName?: string;
  googlePlaceId?: string | null;
  formattedAddress?: string;
  ianaTz?: string | null;
  elevationM?: number | null;
  dayDate: string;
  lat?: number | null;
  lng?: number | null;
  arriveTime?: string | null;
}
interface Snapshot {
  stops: Row[];
  wishlist: { id: string }[];
  container: { id: string; title: string };
}

const dayOf = (page: Page, day: string) =>
  page.locator(`[data-testid="trip-day"][data-day="${day}"]`);

/** The titles of a day's stops, in the order shown. */
const stopTitles = (page: Page, day: string): Promise<string[]> =>
  dayOf(page, day)
    .getByTestId('trip-stop')
    .evaluateAll((cards) =>
      cards.map((card) => card.querySelector('.stop-title')?.textContent.trim() ?? ''),
    );

test('a trip is made from + New and has its four tabs', async ({ page }) => {
  await openApp(page);
  await showSidebar(page);
  await sidebar(page).getByTestId('add-board').click();
  const picker = page.getByTestId('template-picker');
  await expect(picker.getByTestId('new-trip-xlsx')).toBeVisible();
  await picker.getByTestId('new-title').fill('Spring Trip');
  await picker.getByTestId('new-trip').click();
  await expect(page).toHaveURL(/\/w\/[^/]+\/trips\/[^/?]+$/);
  await expect(page.getByTestId('trip-title')).toContainText('Spring Trip');
  await expect(page.getByTestId('trip-plan')).toBeVisible();
  for (const [tab, panel] of [
    ['bookings', 'trip-bookings'],
    ['expenses', 'trip-expenses'],
    ['prep', 'trip-prep'],
  ] as const) {
    await page.getByTestId(`trip-tab-${tab}`).click();
    await expect(page).toHaveURL(new RegExp(`\\?tab=${tab}$`));
    await expect(page.getByTestId(panel)).toBeVisible();
  }
  await page.getByTestId('trip-tab-plan').click();
  await expect(page).toHaveURL(/\/trips\/[^/?]+$/);
});

test('a trip read from a sheet says what it read and what it left out', async ({ page }) => {
  await openApp(page);
  await showSidebar(page);
  await sidebar(page).getByTestId('add-board').click();
  await page
    .getByTestId('template-picker')
    .getByTestId('new-trip-xlsx-input')
    .setInputFiles({
      name: 'synthetic-trip.xlsx',
      mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
      buffer: Buffer.from('PK synthetic workbook'),
    });
  await expect(page).toHaveURL(/\/w\/[^/]+\/trips\/[^/?]+$/);
  await expect(page.getByTestId('trip-title')).toContainText('synthetic-trip');
  const notice = page.getByTestId('trip-notice');
  await expect(notice.getByTestId('trip-imported')).toContainText('0 stops');
  await notice.getByTestId('trip-import-skipped').locator('summary').click();
  await expect(notice.getByTestId('trip-import-skipped')).toContainText(
    'workbook_not_read_in_memory',
  );
  await notice.getByRole('button').click();
  await expect(page.getByTestId('trip-notice')).toHaveCount(0);
});

test('the plan: sticky days, booking banners, stops apart from legs, a short leg rippled', async ({
  page,
}) => {
  const trip = await openSeededTrip(page);
  const [first, second, last] = trip.days;
  await expect(page.getByTestId('trip-day-pill')).toHaveCount(3);
  expect(
    await page.getByTestId('trip-day-pills').evaluate((bar) => getComputedStyle(bar).position),
  ).toBe('sticky');

  const day = dayOf(page, first);
  await expect(day.getByTestId('trip-banner-flight')).toContainText('XX123');
  await expect(day.getByTestId('trip-banner-flight')).toContainText('SYN4PN');
  await expect(day.getByTestId('trip-banner-pickup')).toContainText('Example Cars');
  // A one-way rental: picked up at its origin, returned at its destination.
  await expect(day.getByTestId('trip-banner-pickup').getByTestId('trip-rental-place')).toHaveText(
    'Sample Airport desk',
  );
  await expect(
    dayOf(page, last).getByTestId('trip-banner-return').getByTestId('trip-rental-place'),
  ).toHaveText('Made-up Harbor desk');
  await expect(day.getByTestId('trip-banner-lodging')).toContainText('Example Inn');
  await expect(day.getByTestId('trip-free-cancel')).toBeVisible();
  const order = await day
    .locator('[data-testid^="trip-banner-"], [data-testid="trip-stop"]')
    .evaluateAll((items) => items.map((item) => item.getAttribute('data-testid')));
  expect(order).toEqual([
    'trip-banner-flight',
    'trip-banner-pickup',
    'trip-stop',
    'trip-stop',
    'trip-stop',
    'trip-banner-lodging',
  ]);
  await expect(dayOf(page, last).getByTestId('trip-banner-checkout')).toBeVisible();
  await expect(dayOf(page, last).getByTestId('trip-banner-return')).toBeVisible();

  // Legs are their own rows between the cards, not inside them.
  await expect(day.getByTestId('trip-leg')).toHaveCount(2);
  await expect(day.getByTestId('trip-stop').getByTestId('trip-leg')).toHaveCount(0);
  await expect(day.getByTestId('trip-leg').first()).toContainText('42 km');

  const conflict = day.getByTestId('trip-conflict');
  await expect(conflict).toHaveCount(1);
  await expect(conflict).toContainText('15');
  await day.getByTestId('trip-shift-15').click();
  await expect(conflict).toHaveCount(0);
  await expect(stopCard(page, 'Made-up Harbor')).toContainText('13:35');
  await expect(stopCard(page, 'Pretend Market')).toContainText('16:15');

  await page.getByTestId('trip-day-pill').nth(1).click();
  await expect(page.getByTestId('trip-day')).toHaveCount(1);
  await expect(dayOf(page, second)).toBeVisible();
  await page.getByTestId('trip-day-all').click();
  await expect(page.getByTestId('trip-day')).toHaveCount(3);
});

test('stops move up and down and to another day', async ({ page }) => {
  const trip = await openSeededTrip(page);
  const [first, second] = trip.days;
  await stopCard(page, 'Pretend Market').getByTestId('trip-stop-up').click();
  await expect
    .poll(() => stopTitles(page, first))
    .toEqual(['Sample Lookout', 'Pretend Market', 'Made-up Harbor']);
  await stopCard(page, 'Sample Lookout').getByTestId('trip-stop-down').click();
  await expect
    .poll(() => stopTitles(page, first))
    .toEqual(['Pretend Market', 'Sample Lookout', 'Made-up Harbor']);

  await stopCard(page, 'Pretend Market').locator('button.stop-main').click();
  const drawer = page.getByTestId('trip-stop-drawer');
  await expect(drawer).toBeVisible();
  await drawer.getByTestId('trip-stop-day').fill(second);
  await drawer.getByTestId('trip-stop-save').click();
  await expect(drawer).toBeHidden();
  await expect.poll(() => stopTitles(page, second)).toContain('Pretend Market');
  await expect.poll(() => stopTitles(page, first)).not.toContain('Pretend Market');
});

test('the map: a pin selects its card and a card its pin', async ({ page }) => {
  const trip = await openSeededTrip(page);
  const { stops } = await snapshotOf<Snapshot>(page, trip);
  const lookout = stops.find((stop) => stop.title === 'Sample Lookout');
  const ridge = stops.find((stop) => stop.title === 'Fictional Ridge');
  const opener = page.getByTestId('trip-map-open');
  const sheet = (await opener.isVisible()) ? opener : undefined;
  if (sheet) await sheet.click();
  const map = page.getByTestId('trip-map');
  await expect(map.getByTestId('trip-map-pin')).toHaveCount(5);
  await expect(map.getByTestId('trip-map-lodging')).toHaveCount(1);
  await expect(map.getByTestId('trip-map-leg').first()).toBeVisible();
  await map.locator(`[data-pin="${lookout?.id ?? ''}"]`).click();
  await expect(map.locator(`[data-pin="${lookout?.id ?? ''}"]`)).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(page.getByTestId('trip-map-selected')).toBeVisible();
  if (sheet) await page.getByTestId('trip-map-close').click();
  await expect(stopCard(page, 'Sample Lookout')).toHaveAttribute('data-selected', '');

  await stopCard(page, 'Fictional Ridge').locator('button.stop-main').click();
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('trip-stop-drawer')).toBeHidden();
  if (sheet) await sheet.click();
  await expect(map.locator(`[data-pin="${ridge?.id ?? ''}"]`)).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(map.getByTestId('trip-map-fit')).toBeVisible();
});

test('a pasted Google Maps link is read on the device into the stop', async ({ page }) => {
  const trip = await openSeededTrip(page);
  await dayOf(page, trip.days[1]).getByTestId('trip-add-stop').click();
  const drawer = page.getByTestId('trip-stop-drawer');
  await drawer.getByTestId('trip-stop-title').fill('Pasted Spot');
  await drawer
    .getByTestId('trip-place-input')
    .fill(
      'https://www.google.com/maps/place/Sample+Spot/@33.1,126.2,15z/data=!4m6!3m5!8m2!3d33.4507!4d126.9184',
    );
  await expect(drawer.getByTestId('trip-place-found')).toContainText(
    'Sample Spot · 33.45070, 126.91840',
  );
  await drawer.getByTestId('trip-stop-save').click();
  await expect(drawer).toBeHidden();
  await expect(stopCard(page, 'Pasted Spot')).toBeVisible();
  const { stops } = await snapshotOf<Snapshot>(page, trip);
  const pasted = stops.find((stop) => stop.title === 'Pasted Spot');
  expect([pasted?.lat, pasted?.lng, pasted?.placeName]).toEqual([33.4507, 126.9184, 'Sample Spot']);

  // A stop moved to pasted coordinates keeps nothing of its old place; a height is a number.
  await stopCard(page, 'Fictional Ridge').locator('button.stop-main').click();
  await drawer.getByTestId('trip-place-input').fill(`33°22'30"N 126°31'48"E`);
  await expect(drawer.getByTestId('trip-place-found')).toContainText('33.37500, 126.53000');
  await drawer.locator('details.more > summary').click();
  await drawer.getByTestId('trip-stop-elevation').fill('1950');
  await drawer.getByTestId('trip-stop-save').click();
  await expect(drawer).toBeHidden();
  await expect
    .poll(async () => {
      const ridge = (await snapshotOf<Snapshot>(page, trip)).stops.find(
        (stop) => stop.title === 'Fictional Ridge',
      );
      return [
        ridge?.lat,
        ridge?.googlePlaceId,
        ridge?.formattedAddress,
        ridge?.ianaTz,
        ridge?.elevationM,
      ];
    })
    .toEqual([33.375, null, '', null, 1950]);
});

test('one line a day, and Plan B into a day', async ({ page }) => {
  const trip = await openSeededTrip(page);
  await page.getByTestId('trip-one-line').click();
  await expect(page.getByTestId('trip-one-line-day')).toHaveCount(3);
  await expect(page.getByTestId('trip-stop')).toHaveCount(0);
  await page.getByTestId('trip-one-line').click();
  await expect(page.getByTestId('trip-stop')).toHaveCount(5);

  await page.getByTestId('trip-planb-open').click();
  const drawer = page.getByTestId('trip-planb-drawer');
  await expect(drawer.getByTestId('trip-planb-item')).toContainText('Hidden Falls');
  await drawer.getByTestId('trip-planb-day').selectOption(trip.days[1]);
  await drawer.getByTestId('trip-planb-promote').click();
  await expect.poll(() => stopTitles(page, trip.days[1])).toContain('Hidden Falls');
  expect((await snapshotOf<Snapshot>(page, trip)).wishlist).toEqual([]);
});

test('bookings: filters, the reference to copy, and a voucher in the file viewer', async ({
  page,
}) => {
  await openSeededTrip(page, 'bookings');
  await expect(page.getByTestId('trip-booking')).toHaveCount(3);
  await page.getByTestId('trip-filter-flight').click();
  await expect(page.getByTestId('trip-booking')).toHaveCount(1);
  const flight = page.getByTestId('trip-booking');
  await expect(flight.getByTestId('trip-pnr')).toContainText('SYN4PN');
  await expect(flight.getByTestId('trip-baggage')).toContainText('23 kg');
  await flight.getByTestId('trip-voucher-input').setInputFiles({
    name: 'boarding-pass.txt',
    mimeType: 'text/plain',
    buffer: Buffer.from('Synthetic boarding pass XX123'),
  });
  const voucher = flight.getByTestId('trip-voucher');
  await expect(voucher).toHaveCount(1);
  await voucher.click();
  await expect(page.getByTestId('file-viewer')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('file-viewer')).toBeHidden();
  await page.getByTestId('trip-filter-all').click();
  await expect(page.getByTestId('trip-booking')).toHaveCount(3);

  // A cost that is not an amount of its currency is told, not saved as no cost.
  await page.getByTestId('trip-booking-edit').first().click();
  const drawer = page.getByTestId('trip-booking-drawer');
  await drawer.getByTestId('trip-booking-cost').fill('12.345');
  await drawer.getByTestId('trip-booking-save').click();
  await expect(drawer.getByTestId('trip-booking-cost-invalid')).toBeVisible();
  await expect(drawer.getByTestId('trip-booking-cost')).toHaveAttribute('aria-invalid', 'true');
  await drawer.getByTestId('trip-drawer-close').click();
  await expect(drawer).toBeHidden();
});

test('expenses: a day is shared among those there that day', async ({ page }) => {
  const trip = await openSeededTrip(page, 'expenses');
  const balances = page.getByTestId('trip-balances');
  await expect(balances).toContainText('Cho');
  await expect(balances).toContainText('₩30,000');
  const transfers = page.getByTestId('trip-transfer');
  await expect(transfers).toHaveCount(2);
  await expect(transfers.first()).toContainText('Cho');
  await expect(transfers.first()).toContainText('₩15,000');
  await expect(page.getByTestId('trip-settle-total')).toContainText('₩180,000');

  // A saved rate can be put right; one that is not a rate is told and not saved.
  const usd = page.locator('[data-testid="trip-rate"][data-currency="USD"]');
  const rate = usd.getByTestId('trip-rate-input');
  await expect(rate).toHaveValue('1350');
  await rate.fill('abc');
  await usd.getByTestId('trip-rate-save').click();
  await expect(usd.getByTestId('trip-rate-problem')).toBeVisible();
  await rate.fill('1,400');
  await usd.getByTestId('trip-rate-save').click();
  await expect(usd.getByTestId('trip-rate-problem')).toHaveCount(0);
  await expect
    .poll(
      async () =>
        (await snapshotOf<{ settings: { exchangeRates: Record<string, number> } }>(page, trip))
          .settings.exchangeRates.USD,
    )
    .toBe(1400);

  // Another changes who paid while the drawer is open: a new title saved leaves the payer theirs.
  interface Expenses {
    expenses: { id: string; title: string; paidByTravelerId: string | null }[];
    travelers: { id: string; name: string }[];
  }
  const before = await snapshotOf<Expenses>(page, trip);
  const fuel = before.expenses.find((one) => one.title === 'Fuel');
  const cho = before.travelers.find((one) => one.name === 'Cho');
  await page
    .getByTestId('trip-expense')
    .filter({ hasText: 'Fuel' })
    .getByRole('button', { name: /Fuel/ })
    .click();
  const drawer = page.getByTestId('trip-expense-drawer');
  await expect(drawer.getByTestId('trip-expense-title')).toHaveValue('Fuel');
  await page.evaluate(
    async ({ workspaceId, tripId, expenseId, payer }) => {
      const dev = (
        window as unknown as {
          fvociDev: {
            backend: { trips(): Promise<{ patch(...args: unknown[]): Promise<unknown> }> };
          };
        }
      ).fvociDev;
      const trips = await dev.backend.trips();
      await trips.patch(workspaceId, tripId, 'expenses', expenseId, { paidByTravelerId: payer });
    },
    { ...trip, expenseId: fuel?.id, payer: cho?.id },
  );
  await drawer.getByTestId('trip-expense-title').fill('Fuel and tolls');
  await drawer.getByTestId('trip-expense-save').click();
  await expect(drawer).toBeHidden();
  await expect
    .poll(async () => {
      const after = await snapshotOf<Expenses>(page, trip);
      const saved = after.expenses.find((one) => one.id === fuel?.id);
      return [saved?.title, saved?.paidByTravelerId];
    })
    .toEqual(['Fuel and tolls', cho?.id]);
});

test('a member who may only read gets the details of a stop and no control to change', async ({
  page,
}) => {
  await openSeededTrip(page, '', { readOnly: true });
  await expect
    .poll(() => page.evaluate(() => (window as { readOnlyAsked?: boolean }).readOnlyAsked))
    .toBe(true);
  await expect(page.getByTestId('trip-add-stop')).toHaveCount(0);
  await stopCard(page, 'Sample Lookout').locator('button.stop-main').click();
  const details = page.getByTestId('trip-stop-details');
  await expect(details.getByTestId('trip-stop-notes')).toContainText('Lot B behind the kiosk');
  await expect(page.getByTestId('trip-stop-drawer')).toHaveCount(0);
  await details.getByTestId('trip-drawer-close').click();
  await page.getByTestId('trip-planb-open').click();
  const planB = page.getByTestId('trip-planb-drawer');
  await expect(planB.getByTestId('trip-planb-item')).toContainText('Hidden Falls');
  for (const absent of ['trip-planb-promote', 'trip-planb-add', 'trip-planb-day']) {
    await expect(planB.getByTestId(absent)).toHaveCount(0);
  }
  await planB.getByTestId('trip-drawer-close').click();
  await page.getByTestId('trip-tab-expenses').click();
  await expect(page.locator('[data-testid="trip-rate"][data-currency="USD"]')).toContainText(
    '1 USD = 1350 KRW',
  );
  await expect(page.getByTestId('trip-rate-input')).toHaveCount(0);
});

test('a booking of a kind this app does not know leaves the trip open', async ({ page }) => {
  const trip = await openSeededTrip(page);
  await page.evaluate(async ({ workspaceId, tripId, today }) => {
    const dev = (
      window as unknown as {
        fvociDev: { backend: { trips(): Promise<{ add(...args: unknown[]): Promise<unknown> }> } };
      }
    ).fvociDev;
    const trips = await dev.backend.trips();
    await trips.add(workspaceId, tripId, 'bookings', {
      bookingKind: 'car_ferry',
      provider: 'Example Ferry',
      startAt: `${today}T07:00`,
    });
  }, trip);
  await goInside(page, '/');
  await goInside(page, `/w/${trip.workspaceId}/trips/${trip.tripId}`);
  await expect(page.getByTestId('trip-stop')).toHaveCount(5);
  await page.getByTestId('trip-tab-bookings').click();
  await expect(page.getByTestId('trip-booking')).toHaveCount(4);
  await expect(page.getByTestId('trip-booking').filter({ hasText: 'Example Ferry' })).toContainText(
    'car_ferry',
  );
});

test('prep: shared and own packing, whom to call', async ({ page }) => {
  await openSeededTrip(page, 'prep');
  await expect(page.getByTestId('trip-packing-shared')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByTestId('trip-packing-item')).toHaveText([/Tent/]);
  await page.getByTestId('trip-packing-personal').click();
  await expect(page.getByTestId('trip-packing-item')).toHaveText([/Sunglasses/]);
  await page.getByTestId('trip-packing-item').getByRole('checkbox').check();
  await expect(page.getByTestId('trip-packing-progress')).toContainText('1');
  await expect(page.getByTestId('trip-call')).toHaveAttribute('href', 'tel:+8220000000');
  await expect(page.getByTestId('trip-needs-input')).toHaveCount(1);
  await page.getByTestId('trip-presets').click();
  await expect(page.getByTestId('trip-task')).toHaveCount(6);
});

test('a phone’s width: nothing wider than the screen on any tab', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openSeededTrip(page);
  for (const tab of ['plan', 'bookings', 'expenses', 'prep']) {
    await page.getByTestId(`trip-tab-${tab}`).click();
    await expect(page.getByTestId(`trip-tab-${tab}`)).toHaveAttribute('aria-selected', 'true');
    expect(await overflowOf(page)).toBeLessThanOrEqual(0);
    expect(
      await tripScreen(page).evaluate((screen) => screen.scrollWidth - screen.clientWidth),
    ).toBeLessThanOrEqual(0);
  }
});

test.describe('on a phone', () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test('every control of every tab and drawer is at least 44 px to the finger', async ({
    page,
  }) => {
    await openSeededTrip(page);
    const small: string[] = [];
    let selects = 0;
    const sweep = async (where: string, within?: string) => {
      small.push(...(await smallTargets(page, within)).map((one) => `${where}: ${one}`));
      const fonts = await smallFonts(page, within);
      selects += fonts.selects;
      small.push(...fonts.small.map((one) => `${where}: ${one}`));
    };
    /** Opens a drawer by `opener`, sweeps it, and closes it. */
    const drawer = async (opener: Locator, id: string) => {
      await opener.click();
      const sheet = page.getByTestId(id);
      await expect(sheet).toBeVisible();
      await sweep(id, id);
      await sheet.getByTestId('trip-drawer-close').click();
      await expect(sheet).toBeHidden();
    };
    for (const tab of ['plan', 'bookings', 'expenses', 'prep']) {
      await page.getByTestId(`trip-tab-${tab}`).click();
      await expect(page.getByTestId(`trip-tab-${tab}`)).toHaveAttribute('aria-selected', 'true');
      await sweep(tab);
    }
    await page.getByTestId('trip-tab-plan').click();
    await drawer(stopCard(page, 'Sample Lookout').locator('button.stop-main'), 'trip-stop-drawer');
    await drawer(page.getByTestId('trip-planb-open'), 'trip-planb-drawer');
    await drawer(page.getByTestId('trip-settings'), 'trip-settings-drawer');
    await page.getByTestId('trip-map-open').click();
    await expect(page.getByTestId('trip-map-pin')).toHaveCount(5);
    await sweep('map');
    await page.getByTestId('trip-map-close').click();
    await page.getByTestId('trip-tab-bookings').click();
    await drawer(page.getByTestId('trip-booking-edit').first(), 'trip-booking-drawer');
    await page.getByTestId('trip-tab-expenses').click();
    await drawer(page.getByTestId('trip-add-expense'), 'trip-expense-drawer');
    await drawer(page.getByTestId('trip-add-traveler'), 'trip-traveler-drawer');
    await page.getByTestId('trip-tab-prep').click();
    await drawer(page.getByTestId('trip-add-contact'), 'trip-contact-drawer');
    expect(small).toEqual([]);
    // Every list to pick from of the drawers was seen at 16 px (none zooms the phone).
    expect(selects).toBe(6);
  });

  test('a traveler’s long name stays inside the expense drawer', async ({ page }) => {
    const trip = await openSeededTrip(page);
    await page.evaluate(async ({ workspaceId, tripId }) => {
      const dev = (
        window as unknown as {
          fvociDev: {
            backend: { trips(): Promise<{ add(...args: unknown[]): Promise<unknown> }> };
          };
        }
      ).fvociDev;
      const trips = await dev.backend.trips();
      await trips.add(workspaceId, tripId, 'travelers', { name: 'Synthetic'.repeat(20) });
    }, trip);
    await goInside(page, '/');
    await goInside(page, `/w/${trip.workspaceId}/trips/${trip.tripId}?tab=expenses`);
    await page.getByTestId('trip-add-expense').click();
    const drawer = page.getByTestId('trip-expense-drawer');
    await expect(drawer).toBeVisible();
    /** How far anything in the drawer reaches past its right edge, in pixels. */
    const past = () =>
      drawer.evaluate((sheet) => {
        const edge = sheet.getBoundingClientRect().right;
        return Math.max(
          ...[...sheet.querySelectorAll('*')].map(
            (one) => one.getBoundingClientRect().right - edge,
          ),
        );
      });
    const longest = await drawer.getByTestId('trip-expense-payer').locator('option').count();
    await drawer.getByTestId('trip-expense-payer').selectOption({ index: longest - 1 });
    expect(await past()).toBeLessThanOrEqual(0.5);
    for (const mode of ['trip-split-selected', 'trip-split-exact']) {
      await drawer.getByTestId(mode).check();
      expect(await past()).toBeLessThanOrEqual(0.5);
    }
    expect(await overflowOf(page)).toBeLessThanOrEqual(0);
  });

  for (const size of [
    { width: 390, height: 844 },
    { width: 360, height: 660 },
  ]) {
    test(`${String(size.width)} px wide, a new stop’s day, times and way there fit side by side, a finger tall`, async ({
      page,
    }) => {
      await page.setViewportSize(size);
      await openSeededTrip(page);
      await page.getByTestId('trip-add-stop').first().click();
      const drawer = page.getByTestId('trip-stop-drawer');
      await expect(drawer).toBeVisible();
      await drawer.getByTestId('trip-stop-day').fill('2026-12-18');
      await drawer.getByTestId('trip-stop-depart').fill('23:14');
      // The more fields are a section that opens, its marker turned with it.
      const more = drawer.locator('details');
      await drawer.locator('summary').click();
      await expect(more).toHaveAttribute('open', '');
      await expect(more.locator('summary svg')).toBeVisible();
      expect(
        await drawerProblems(drawer, {
          tall: ['trip-stop-day', 'trip-stop-arrive', 'trip-stop-depart', 'trip-stop-mode'],
          apart: [['trip-stop-arrive', 'trip-stop-depart']],
        }),
      ).toEqual([]);
      // An empty time is as tall as one filled in.
      const arrive = await boxOf(drawer.getByTestId('trip-stop-arrive'));
      const depart = await boxOf(drawer.getByTestId('trip-stop-depart'));
      expect(Math.abs(arrive.height - depart.height)).toBeLessThanOrEqual(1);
      // A date or a time centres its value in its 44 px, as the engines lay it out (`inline-flex`,
      // `flex` once a grid holds it).
      for (const id of ['trip-stop-day', 'trip-stop-arrive', 'trip-stop-depart']) {
        const layout = await drawer.getByTestId(id).evaluate((field) => {
          const style = getComputedStyle(field);
          return `${style.display} ${style.alignItems}`;
        });
        expect(layout, id).toMatch(/^(?:inline-)?flex center$/);
      }
      // The title sits level with the button that closes the drawer.
      const title = await boxOf(drawer.locator('[data-slot="sheet-title"]'));
      const close = await boxOf(drawer.getByTestId('trip-drawer-close'));
      expect(Math.abs(title.y + title.height / 2 - (close.y + close.height / 2))).toBeLessThan(1.5);
      // A new stop can be given up, and nothing was added.
      await drawer.getByTestId('trip-stop-cancel').click();
      await expect(drawer).toBeHidden();
      await expect(page.getByTestId('trip-stop')).toHaveCount(5);
    });
  }

  test('in forced colours a list to pick from is the system’s again, with its arrow', async ({
    page,
  }) => {
    await openSeededTrip(page);
    await page.getByTestId('trip-add-stop').first().click();
    const mode = page.getByTestId('trip-stop-drawer').getByTestId('trip-stop-mode');
    await expect(mode).toBeVisible();
    const look = () =>
      mode.evaluate((list) => {
        const style = getComputedStyle(list);
        return {
          appearance: style.appearance,
          arrow: style.backgroundImage,
          room: style.paddingInlineEnd,
        };
      });
    expect(await look()).toMatchObject({ appearance: 'none', room: '32px' });
    expect((await look()).arrow).toContain('linear-gradient');
    await page.emulateMedia({ forcedColors: 'active' });
    test.skip(
      !(await page.evaluate(() => matchMedia('(forced-colors: active)').matches)),
      'this engine does not emulate forced colours',
    );
    expect(await look()).toEqual({ appearance: 'auto', arrow: 'none', room: '8px' });
  });

  test('a stop’s delete stands apart from its save, at the far side of the footer', async ({
    page,
  }) => {
    await openSeededTrip(page);
    await stopCard(page, 'Sample Lookout').locator('button.stop-main').click();
    const drawer = page.getByTestId('trip-stop-drawer');
    await expect(drawer).toBeVisible();
    const foot = await boxOf(drawer.locator('.drawer-foot'));
    const remove = await boxOf(drawer.getByTestId('trip-stop-delete'));
    const demote = await boxOf(drawer.getByTestId('trip-stop-demote'));
    const save = await boxOf(drawer.getByTestId('trip-stop-save'));
    expect(remove.x - foot.x).toBeLessThanOrEqual(17);
    expect(foot.x + foot.width - (save.x + save.width)).toBeLessThanOrEqual(17);
    expect(demote.x - (remove.x + remove.width)).toBeGreaterThanOrEqual(24);
  });

  test('a booking’s and an expense’s forms fit the phone, their amount wider than its currency', async ({
    page,
  }) => {
    await openSeededTrip(page, 'bookings');
    await page.getByTestId('trip-add-booking').click();
    const booking = page.getByTestId('trip-booking-drawer');
    await expect(booking).toBeVisible();
    expect(
      await drawerProblems(booking, {
        tall: ['trip-booking-kind', 'trip-booking-start-day', 'trip-booking-start-time'],
        apart: [
          ['trip-booking-start-day', 'trip-booking-start-time'],
          ['trip-booking-cost', 'trip-booking-currency'],
        ],
      }),
    ).toEqual([]);
    const cost = await boxOf(booking.getByTestId('trip-booking-cost'));
    const costCurrency = await boxOf(booking.getByTestId('trip-booking-currency'));
    expect(cost.width).toBeGreaterThanOrEqual(1.5 * costCurrency.width);
    await booking.getByTestId('trip-booking-cancel').click();
    await expect(booking).toBeHidden();

    await page.getByTestId('trip-tab-expenses').click();
    await page.getByTestId('trip-add-expense').click();
    const expense = page.getByTestId('trip-expense-drawer');
    await expect(expense).toBeVisible();
    expect(
      await drawerProblems(expense, {
        tall: ['trip-expense-day', 'trip-expense-payer'],
        apart: [['trip-expense-amount', 'trip-expense-currency']],
      }),
    ).toEqual([]);
    const amount = await boxOf(expense.getByTestId('trip-expense-amount'));
    const currency = await boxOf(expense.getByTestId('trip-expense-currency'));
    expect(amount.width).toBeGreaterThanOrEqual(1.5 * currency.width);
  });

  test('packing’s new item keeps a category wide enough to read', async ({ page }) => {
    await openSeededTrip(page, 'prep');
    const adding = page.locator('form', { has: page.getByTestId('trip-new-item') });
    await expect(adding.locator('input')).toHaveCount(2);
    for (const field of await adding.locator('input').all()) {
      expect((await boxOf(field)).width).toBeGreaterThanOrEqual(128);
    }
    expect(await overflowOf(page)).toBeLessThanOrEqual(0);
  });

  test('a balance of ten digits stays on one line, inside the settlement', async ({ page }) => {
    const trip = await openSeededTrip(page);
    // A sum of ten digits paid by one of them, so that each balance is as wide as a trip's can be.
    const { travelers } = await snapshotOf<{ travelers: { id: string }[] }>(page, trip);
    const payer = travelers[0]?.id ?? '';
    await page.evaluate(
      async ({ workspaceId, tripId, today, payer }) => {
        const dev = (
          window as unknown as {
            fvociDev: {
              backend: { trips(): Promise<{ add(...args: unknown[]): Promise<unknown> }> };
            };
          }
        ).fvociDev;
        const trips = await dev.backend.trips();
        await trips.add(workspaceId, tripId, 'expenses', {
          title: 'Synthetic deposit',
          amountMinor: 1_234_567_890,
          currency: 'KRW',
          expenseDate: today,
          paidByTravelerId: payer,
          category: 'other',
        });
      },
      { ...trip, payer },
    );
    await goInside(page, '/');
    await goInside(page, `/w/${trip.workspaceId}/trips/${trip.tripId}?tab=expenses`);
    const balances = page.getByTestId('trip-balances');
    await expect(balances).toContainText(/\d{1,3}(?:,\d{3}){3}/);
    expect(await overflowOf(page)).toBeLessThanOrEqual(0);
    expect(
      await page
        .getByTestId('trip-settlement')
        .evaluate((panel) => panel.scrollWidth - panel.clientWidth),
    ).toBeLessThanOrEqual(0);
    // Each sum is one line: a figure broken over two is misread.
    const broken = await balances.locator('td').evaluateAll((cells) =>
      cells.flatMap((cell) => {
        const range = document.createRange();
        range.selectNodeContents(cell);
        const lines = new Set([...range.getClientRects()].map((one) => Math.round(one.top)));
        return lines.size > 1 ? [cell.textContent.trim()] : [];
      }),
    );
    expect(broken).toEqual([]);
    // The sums are wider than the panel here: their box takes the focus, and the keys scroll it.
    const scroller = balances.locator('xpath=..');
    await expect(scroller).toHaveAttribute('role', 'region');
    await expect(scroller).toHaveAttribute('tabindex', '0');
    await expect(scroller).toHaveAccessibleName('Settle up');
    await scroller.focus();
    await expect(scroller).toBeFocused();
    await page.keyboard.press('ArrowRight');
    await expect.poll(() => scroller.evaluate((box) => box.scrollLeft)).toBeGreaterThan(0);
  });
});

test('an organization’s map key lets a trip show the service’s picture of the days shown', async ({
  page,
}) => {
  await openApp(page, '/?org=1');
  await showSidebar(page);
  const orgHref = await sidebar(page).getByTestId('open-organization').getAttribute('href');
  await goInside(page, orgHref ?? '');
  const geo = page.getByTestId('org-geo');
  await expect(geo.getByTestId('org-geo-key-state')).toBeVisible();
  await geo.getByTestId('org-geo-key').fill('synthetic-key-0042');
  await geo.getByTestId('org-geo-enabled').click();
  await geo.getByTestId('org-geo-save').click();
  await expect(geo.getByTestId('org-geo-key-state')).toContainText('0042');
  await expect(geo.getByTestId('org-geo-key')).toHaveValue('');

  const trip = await openSeededTrip(page, '', { opened: true });
  // The memory backend has no map service: its picture says which days it was asked for.
  await page.evaluate(async () => {
    const dev = (window as unknown as { fvociDev: { backend: { trips(): Promise<object> } } })
      .fvociDev;
    const trips = (await dev.backend.trips()) as {
      staticMap: (ws: string, id: string, ask: { day?: string }) => Promise<Blob>;
    };
    const asked: string[] = [];
    (window as unknown as { asked: string[] }).asked = asked;
    trips.staticMap = (_ws, _id, ask) => {
      asked.push(ask.day ?? 'all');
      return Promise.resolve(
        new Blob(['<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>'], {
          type: 'image/svg+xml',
        }),
      );
    };
  });
  const asked = () => page.evaluate(() => (window as unknown as { asked: string[] }).asked);
  // On a phone the map is a sheet, made anew each time it is opened.
  const narrow = await page.getByTestId('trip-map-open').isVisible();
  if (narrow) await page.getByTestId('trip-map-open').click();
  const map = page.getByTestId('trip-map');
  await map.getByTestId('trip-map-picture-toggle').click();
  const picture = map.getByTestId('trip-map-picture');
  await expect(picture).toBeVisible();
  const first = await picture.getAttribute('src');
  expect(await asked()).toEqual(['all']);
  if (narrow) await page.getByTestId('trip-map-close').click();
  await page.getByTestId('trip-day-pill').nth(1).click();
  if (narrow) {
    await page.getByTestId('trip-map-open').click();
    await map.getByTestId('trip-map-picture-toggle').click();
  }
  // Beside the days, the map stays: the picture of all days is not shown for one.
  await expect.poll(asked).toEqual(['all', trip.days[1]]);
  await expect(picture).toBeVisible();
  expect(await picture.getAttribute('src')).not.toBe(first);
});

test('printed, the trip is one sheet for the car', async ({ page }) => {
  await openSeededTrip(page, 'prep');
  await page.emulateMedia({ media: 'print' });
  const sheet = page.locator('[data-trip-print]');
  await expect(sheet).toBeVisible();
  await expect(sheet).toContainText('Example Inn desk');
  await expect(sheet).toContainText('SYN4PN');
  await expect(page.getByTestId('trip-tab-plan')).toBeHidden();
  await page.emulateMedia({ media: 'screen' });
  await expect(sheet).toBeHidden();
});

test('today shows the trip under way and a free cancellation ending soon', async ({ page }) => {
  const trip = await openSeededTrip(page);
  await goInside(page, '/today');
  const card = page.getByTestId('today-trip');
  await expect(card).toContainText('Synthetic Coast Trip');
  await expect(card).toContainText('Sample Lookout');
  await expect(card).toContainText('Example Air · SYN4PN');
  await expect(page.getByTestId('today-trip-cancel')).toContainText('Example Inn');
  await card.click();
  await expect(page).toHaveURL(new RegExp(`/trips/${trip.tripId}$`));
});

test('settings: a save keeps what another changed meanwhile, and rates follow the home currency', async ({
  page,
}) => {
  const trip = await openSeededTrip(page);
  await page.getByTestId('trip-settings').click();
  const drawer = page.getByTestId('trip-settings-drawer');
  await expect(drawer.getByTestId('trip-home-currency')).toHaveValue('KRW');
  // Another hides the expenses from the public link while the drawer is open.
  await page.evaluate(async ({ workspaceId, tripId }) => {
    const dev = (
      window as unknown as {
        fvociDev: {
          backend: { trips(): Promise<{ putSettings(...args: unknown[]): Promise<unknown> }> };
        };
      }
    ).fvociDev;
    await (await dev.backend.trips()).putSettings(workspaceId, tripId, { shareHideExpenses: true });
  }, trip);
  await drawer.getByTestId('trip-home-currency').fill('USD');
  await drawer.getByTestId('trip-settings-save').click();
  await expect(drawer).toBeHidden();
  type Settings = {
    settings: {
      homeCurrency: string;
      shareHideExpenses: boolean;
      exchangeRates: Record<string, number>;
    };
  };
  await expect
    .poll(async () => (await snapshotOf<Settings>(page, trip)).settings)
    .toMatchObject({
      homeCurrency: 'USD',
      shareHideExpenses: true,
      exchangeRates: { KRW: 0.000740741 },
    });
  const { exchangeRates } = (await snapshotOf<Settings>(page, trip)).settings;
  expect(exchangeRates).not.toHaveProperty('USD');
});

test('the companions’ link, and the trip read by it without signing in', async ({ page }) => {
  const trip = await openSeededTrip(page);
  await page.getByTestId('trip-share').click();
  const dialog = page.getByTestId('trip-share-dialog');
  await dialog.getByTestId('share-public').click();
  await expect(dialog.getByTestId('share-link')).toHaveValue(
    new RegExp(`/shared/${trip.tripId}\\?r=`),
  );
  const shared = await sharedJson(page, trip);
  await page.route('**/api/v1/**', async (route) => {
    const { pathname } = new URL(route.request().url());
    if (pathname === `/api/v1/shared/${trip.tripId}`)
      await route.fulfill({ json: shared.container });
    else if (pathname === `/api/v1/shared/${trip.tripId}/trip`)
      await route.fulfill({ json: shared });
    else await route.fulfill({ status: 404, json: { detail: 'not found' } });
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`/shared/${trip.tripId}?r=synthetic-token`);
  await expect(page.getByTestId('shared-trip')).toBeVisible();
  await expect(page.getByTestId('trip-title')).toContainText('Synthetic Coast Trip');
  await expect(page.getByTestId('trip-stop')).toHaveCount(5);
  for (const absent of ['trip-add-stop', 'trip-settings', 'trip-share', 'trip-stop-up']) {
    await expect(page.getByTestId(absent)).toHaveCount(0);
  }
  // A companion reads a stop's notes in a drawer that changes nothing.
  await stopCard(page, 'Sample Lookout').locator('button.stop-main').click();
  const details = page.getByTestId('trip-stop-details');
  await expect(details.getByTestId('trip-stop-notes')).toContainText('Lot B behind the kiosk');
  await expect(details.getByTestId('trip-stop-notes')).toContainText('Sunrise side is windy');
  await expect(details.locator('input, textarea, select')).toHaveCount(0);
  await details.getByTestId('trip-drawer-close').click();
  await expect(details).toBeHidden();
  await page.getByTestId('trip-stop-map').first().click();
  await expect(page.getByTestId('trip-link-google').first()).toHaveAttribute(
    'href',
    /^https:\/\/www\.google\.com\/maps\//,
  );
  await expect(page.getByTestId('trip-link-apple').first()).toHaveAttribute(
    'href',
    /^https:\/\/maps\.apple\.com\//,
  );
  // The map is a sheet over the page: what is under it is out of reach until it is closed.
  await expect
    .poll(() =>
      page.getByTestId('trip-tab-bookings').evaluate((tab) => tab.closest('[inert]') !== null),
    )
    .toBe(true);
  await page.getByTestId('trip-map-close').click();
  expect(await overflowOf(page)).toBeLessThanOrEqual(0);
  await page.getByTestId('trip-tab-bookings').click();
  await expect(page.getByTestId('trip-pnr').first()).toBeVisible();
  await page.getByTestId('trip-tab-prep').click();
  await expect(page.getByTestId('trip-call')).toHaveAttribute('href', 'tel:+8220000000');
  expect(await overflowOf(page)).toBeLessThanOrEqual(0);

  // A change is read again when the page comes back into view.
  shared.packingItems.push({ ...shared.packingItems[0], id: 'packing-new', title: 'Rain jacket' });
  await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await expect(page.getByTestId('trip-packing-item')).toContainText(['Tent', 'Rain jacket']);
});

/** The trip as the server gives it to a reader by the link: no geo status, a container of the wire. */
async function sharedJson(page: Page, trip: SeededTrip) {
  const snapshot = await snapshotOf<
    Snapshot & { packingItems: Record<string, unknown>[]; geoStatus?: unknown }
  >(page, trip);
  const { geoStatus: _geo, container, ...rest } = snapshot;
  return {
    ...rest,
    container: {
      id: container.id,
      workspaceId: '',
      kind: 'trip',
      title: container.title,
      visibility: 'private',
      icon: '✈️',
      description: '',
      cardProperties: [],
      properties: {},
      createdBy: '',
      modifiedBy: '',
      createdAt: 1,
      updatedAt: 1,
    },
  };
}

/** The fields under 16 px (a phone zooms into them), and how many lists to pick from were seen. */
function smallFonts(
  page: Page,
  within = 'trip-screen',
): Promise<{ small: string[]; selects: number }> {
  return page.evaluate((root) => {
    const fields = [
      ...document.querySelectorAll<HTMLElement>(
        `[data-testid="${root}"] :is(select, textarea, input:not([type="checkbox"], [type="radio"], [type="file"], [type="hidden"]))`,
      ),
    ].filter((field) => {
      const box = field.getBoundingClientRect();
      return box.width > 0 && box.height > 0 && !field.closest('[inert], .sr-only');
    });
    return {
      selects: fields.filter((field) => field.tagName === 'SELECT').length,
      small: fields.flatMap((field) => {
        const size = parseFloat(getComputedStyle(field).fontSize);
        if (size >= 16) return [];
        const name = field.dataset.testid ?? field.tagName.toLowerCase();
        return [`${name} ${String(size)}px`];
      }),
    };
  }, within);
}

/** Where `locator` is on the page; it fails when it is not laid out. */
async function boxOf(
  locator: Locator,
): Promise<{ x: number; y: number; width: number; height: number }> {
  const box = await locator.boundingBox();
  if (!box) throw new Error(`${locator.toString()} is not laid out`);
  return box;
}

/**
 * What of a drawer's form is out of place on a phone: its body scrolls sideways, a field
 * reaches past the drawer's edges, two fields of a row (`apart`) touch, or a list to pick from
 * or a field of `tall` is shorter than a finger (44 px, less a rounding).
 */
function drawerProblems(
  drawer: Locator,
  { tall, apart }: { tall: string[]; apart: [string, string][] },
): Promise<string[]> {
  return drawer.evaluate(
    (sheet, { tall, apart }) => {
      const problems: string[] = [];
      const body = sheet.querySelector('.drawer-body');
      if (!body) return ['no body'];
      if (body.scrollWidth > body.clientWidth)
        problems.push(`body ${String(body.scrollWidth - body.clientWidth)} px wider`);
      const edge = sheet.getBoundingClientRect();
      const named = (id: string) => sheet.querySelector<HTMLElement>(`[data-testid="${id}"]`);
      const fields = [...body.querySelectorAll<HTMLElement>('input, select, textarea')].filter(
        (field) => field.getBoundingClientRect().width > 0 && !field.closest('[inert]'),
      );
      for (const field of fields) {
        const box = field.getBoundingClientRect();
        const name = field.dataset.testid ?? field.getAttribute('aria-label') ?? field.tagName;
        if (box.left < edge.left - 0.5 || box.right > edge.right + 0.5)
          problems.push(`${name} ${box.left.toFixed(1)}–${box.right.toFixed(1)} outside`);
      }
      const short = [...tall.map(named), ...fields.filter((field) => field.tagName === 'SELECT')];
      for (const field of new Set(short)) {
        if (!field) problems.push('a field of `tall` is missing');
        else if (field.getBoundingClientRect().height < 43.5)
          problems.push(
            `${field.dataset.testid ?? field.tagName} ${field.getBoundingClientRect().height.toFixed(1)} px tall`,
          );
      }
      for (const [left, right] of apart) {
        const one = named(left)?.getBoundingClientRect();
        const other = named(right)?.getBoundingClientRect();
        if (!one || !other) problems.push(`${left} or ${right} is missing`);
        else if (one.right + 4 > other.left) problems.push(`${left} touches ${right}`);
      }
      return problems;
    },
    { tall, apart },
  );
}

/** The controls of the trip shorter or narrower than a finger, named by test id or text. */
function smallTargets(page: Page, within = 'trip-screen'): Promise<string[]> {
  return page.evaluate(
    (root) =>
      [
        ...document.querySelectorAll<HTMLElement>(
          `[data-testid="${root}"] :is(button, a[href], input:not([type="hidden"]), select, [role="switch"], [role="tab"], [role="button"])`,
        ),
      ].flatMap((control) => {
        // A switch or a box to tick is reached by its label.
        const labelled =
          control.getAttribute('role') === 'switch' ||
          (control instanceof HTMLInputElement && ['checkbox', 'radio'].includes(control.type));
        const target = labelled ? (control.closest('label') ?? control) : control;
        const box = target.getBoundingClientRect();
        const style = getComputedStyle(control);
        if (box.width === 0 || box.height === 0 || style.visibility === 'hidden') return [];
        if (control.closest('[inert], [aria-hidden="true"], .sr-only')) return [];
        if (box.width >= 43.5 && box.height >= 43.5) return [];
        const name =
          control.dataset.testid ?? control.getAttribute('aria-label') ?? control.textContent;
        return [
          `${name.trim().slice(0, 30)} ${String(Math.round(box.width))}×${String(Math.round(box.height))}`,
        ];
      }),
    within,
  );
}
