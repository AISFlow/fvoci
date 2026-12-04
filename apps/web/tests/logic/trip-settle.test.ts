import { describe, expect, it } from 'vitest';

import {
  computeSettlement,
  currencyExponent,
  minimizeTransfers,
  rebasedRates,
  splitEqual,
  toHomeMinor,
} from '../../src/lib/logic/trip-settle.ts';
import { formatMoney, parseMoney } from '../../src/lib/logic/trip-timeline.ts';

import { expense, traveler } from './support/trip-fixtures.ts';

const KRW = { homeCurrency: 'KRW', exchangeRates: { USD: 1350, JPY: 9.1 } };

describe('money', () => {
  it('knows the minor units of a currency', () => {
    expect(currencyExponent('KRW')).toBe(0);
    expect(currencyExponent('JPY')).toBe(0);
    expect(currencyExponent('usd')).toBe(2);
    expect(currencyExponent('BHD')).toBe(3);
  });

  it('converts into the home currency at one unit = rate home units', () => {
    expect(toHomeMinor(1000, 'USD', 'KRW', KRW.exchangeRates)).toBe(13_500);
    expect(toHomeMinor(1000, 'JPY', 'KRW', KRW.exchangeRates)).toBe(9_100);
    expect(toHomeMinor(5000, 'KRW', 'KRW', {})).toBe(5000);
    expect(toHomeMinor(100, 'EUR', 'KRW', KRW.exchangeRates)).toBeUndefined();
  });

  it('reads and writes amounts by the currency', () => {
    expect(parseMoney('12,000', 'KRW')).toBe(12_000);
    expect(parseMoney('12.5', 'USD')).toBe(1250);
    expect(parseMoney('12.555', 'USD')).toBeUndefined();
    expect(parseMoney('1.5', 'KRW')).toBeUndefined();
    expect(formatMoney(1250, 'USD', 'en-US')).toBe('$12.50');
  });

  it('splits evenly, the first ones taking the rest', () => {
    expect(splitEqual(100, 3)).toEqual([34, 33, 33]);
    expect(splitEqual(0, 2)).toEqual([0, 0]);
    expect(splitEqual(10, 0)).toEqual([]);
  });
});

describe('settling up', () => {
  const travelers = [
    traveler({ id: 'a', name: 'Ari', sortOrder: 10 }),
    traveler({ id: 'b', name: 'Bom', sortOrder: 20 }),
    traveler({
      id: 'c',
      name: 'Cho',
      sortOrder: 30,
      activeFrom: '2031-05-02',
      activeUntil: '2031-05-03',
    }),
  ];

  it('shares a day among those with the trip that day (segment 1/N)', () => {
    const expenses = [
      expense({
        id: 'e1',
        amountMinor: 90_000,
        currency: 'KRW',
        expenseDate: '2031-05-01',
        paidByTravelerId: 'a',
      }),
      expense({
        id: 'e2',
        amountMinor: 90_000,
        currency: 'KRW',
        expenseDate: '2031-05-02',
        paidByTravelerId: 'b',
      }),
    ];
    const summary = computeSettlement(KRW, travelers, expenses);
    const owed = Object.fromEntries(
      summary.travelerBalances.map((one) => [one.travelerId, one.owedHomeMinor]),
    );
    expect(owed).toEqual({ a: 75_000, b: 75_000, c: 30_000 });
    expect(summary.totalHomeMinor).toBe(180_000);
    expect(summary.totalsByDay.map((day) => day.activeTravelerCount)).toEqual([2, 3]);
    const nets = summary.travelerBalances.reduce((sum, one) => sum + one.netHomeMinor, 0);
    expect(nets).toBe(0);
    expect(summary.transfers).toEqual([
      expect.objectContaining({ fromTravelerId: 'c', toTravelerId: 'a', amountHomeMinor: 15_000 }),
      expect.objectContaining({ fromTravelerId: 'c', toTravelerId: 'b', amountHomeMinor: 15_000 }),
    ]);
  });

  it('adds up several currencies at home and names those without a rate', () => {
    const expenses = [
      expense({ id: 'usd', amountMinor: 2000, currency: 'USD', paidByTravelerId: 'a' }),
      expense({ id: 'jpy', amountMinor: 1000, currency: 'JPY', paidByTravelerId: 'b' }),
      expense({ id: 'eur', amountMinor: 500, currency: 'EUR', paidByTravelerId: 'b' }),
    ];
    const summary = computeSettlement(KRW, travelers.slice(0, 2), expenses);
    expect(summary.totalHomeMinor).toBe(27_000 + 9_100);
    expect(summary.unmappedCurrencies).toEqual(['EUR']);
    expect(summary.totalsByCurrency.map((one) => one.currency)).toEqual(['EUR', 'JPY', 'USD']);
  });

  it('keeps exact shares, the rounding going to the largest remainders', () => {
    const exact = expense({
      id: 'x',
      amountMinor: 1000,
      currency: 'USD',
      paidByTravelerId: 'a',
      splitMode: 'exact_amounts',
      splits: [
        { travelerId: 'a', shareMinor: 1, weight: 0 },
        { travelerId: 'b', shareMinor: 2, weight: 0 },
      ],
    });
    const summary = computeSettlement(KRW, travelers.slice(0, 2), [exact]);
    expect(summary.travelerBalances.map((one) => one.owedHomeMinor)).toEqual([4500, 9000]);
  });

  it('leaves an expense nobody paid out of the balances', () => {
    const summary = computeSettlement(KRW, travelers, [
      expense({ id: 'n', amountMinor: 3000, currency: 'KRW', paidByTravelerId: null }),
    ]);
    expect(summary.unassignedHomeMinor).toBe(3000);
    expect(summary.unassignedExpenseIds).toEqual(['n']);
    expect(summary.transfers).toEqual([]);
  });

  it('settles with the fewest transfers, the largest first', () => {
    const transfers = minimizeTransfers([
      {
        travelerId: 'a',
        travelerName: 'Ari',
        paidHomeMinor: 0,
        owedHomeMinor: 0,
        netHomeMinor: 70,
      },
      {
        travelerId: 'b',
        travelerName: 'Bom',
        paidHomeMinor: 0,
        owedHomeMinor: 0,
        netHomeMinor: -50,
      },
      {
        travelerId: 'c',
        travelerName: 'Cho',
        paidHomeMinor: 0,
        owedHomeMinor: 0,
        netHomeMinor: -20,
      },
    ]);
    expect(
      transfers.map((one) => [one.fromTravelerName, one.toTravelerName, one.amountHomeMinor]),
    ).toEqual([
      ['Bom', 'Ari', 50],
      ['Cho', 'Ari', 20],
    ]);
  });
});

describe('rates when the home currency changes', () => {
  it('carries each rate over to the new home, the old home one over the new one', () => {
    expect(rebasedRates({ USD: 1350, JPY: 9 }, 'KRW', 'USD')).toEqual({
      KRW: 0.000740741,
      JPY: 0.00666667,
    });
    // 100 JPY stays worth what it was: ₩900, now $0.67.
    const back = rebasedRates({ USD: 1350, JPY: 9 }, 'KRW', 'USD');
    expect(100 * (back.JPY ?? 0) * 1350).toBeCloseTo(900, 0);
  });

  it('clears them where the new home has no rate, and keeps them where home stays', () => {
    expect(rebasedRates({ USD: 1350 }, 'KRW', 'EUR')).toEqual({});
    expect(rebasedRates({ USD: 1350 }, 'KRW', 'KRW')).toEqual({ USD: 1350 });
  });
});
