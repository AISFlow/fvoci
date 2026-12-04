/**
 * The settlement of a trip's expenses as the server computes it
 * (`crates/model/src/trip_settlement.rs`): every expense converted to the home
 * currency in minor units, shared by those active on its day (or the ones
 * chosen, or by exact amounts), and the fewest transfers that settle who paid
 * against who owes. Integer minor units throughout; the backend in memory
 * answers with it, and the screens only show what they are given.
 */
import type {
  TripExpense,
  TripSettings,
  TripSettlementSummary,
  TripSettlementTransfer,
  TripTraveler,
  TripTravelerBalance,
} from './trip-wire.ts';

const MAX_AMOUNT_MINOR = 1e15;

/** Decimal places of a currency's minor unit (`KRW` 0, `USD` 2, `KWD` 3). */
export function currencyExponent(code: string): number {
  const upper = code.toUpperCase();
  if (['KRW', 'JPY', 'VND', 'CLP', 'ISK', 'PYG', 'UGX', 'RWF', 'HUF'].includes(upper)) return 0;
  if (['KWD', 'BHD', 'OMR', 'JOD', 'TND'].includes(upper)) return 3;
  return 2;
}

/**
 * `amountMinor` of `currency` in minor units of `home`, at `rates` (one unit of
 * the currency is `rate` units of home); `undefined` without a usable rate.
 */
export function toHomeMinor(
  amountMinor: number,
  currency: string,
  home: string,
  rates: Readonly<Record<string, number>>,
): number | undefined {
  const src = currency.toUpperCase();
  const to = home.toUpperCase();
  if (src === to) return amountMinor;
  const rate = rates[src] ?? rates[currency];
  if (rate === undefined || !Number.isFinite(rate) || rate <= 0) return undefined;
  const value = (amountMinor / 10 ** currencyExponent(src)) * rate * 10 ** currencyExponent(to);
  if (!Number.isFinite(value) || Math.abs(value) > MAX_AMOUNT_MINOR) return undefined;
  return Math.round(value);
}

/** Whether the traveler is with the trip on `date`. */
export function isActiveOn(traveler: TripTraveler, date: string): boolean {
  return (
    (!traveler.activeFrom || date >= traveler.activeFrom) &&
    (!traveler.activeUntil || date <= traveler.activeUntil)
  );
}

/** `total` split into `count` shares that differ by at most one, the larger first. */
export function splitEqual(total: number, count: number): number[] {
  if (count <= 0) return [];
  const base = Math.trunc(total / count);
  const rest = total - base * count;
  const step = rest >= 0 ? 1 : -1;
  return Array.from({ length: count }, (_, i) => (i < Math.abs(rest) ? base + step : base));
}

function exactShares(
  expense: TripExpense,
  home: number,
  rank: ReadonlyMap<string, number>,
): [number, number][] {
  const rows = expense.splits
    .flatMap((split): [number, number][] => {
      const at = rank.get(split.travelerId);
      return at === undefined ? [] : [[at, Math.max(0, split.shareMinor)]];
    })
    .sort((a, b) => a[0] - b[0]);
  const total = rows.reduce((sum, [, share]) => sum + share, 0);
  if (total <= 0) return [];
  let allocated = 0;
  const shares = rows.map(([at, share]) => {
    const floor = Math.floor((home * share) / total);
    allocated += floor;
    return { at, share: floor, rest: (home * share) % total };
  });
  let leftover = home - allocated;
  shares.sort((a, b) => b.rest - a.rest || a.at - b.at);
  for (const entry of shares) {
    if (leftover <= 0) break;
    entry.share += 1;
    leftover -= 1;
  }
  return shares.map(({ at, share }) => [at, share]);
}

function sharesOf(
  expense: TripExpense,
  home: number,
  ordered: readonly TripTraveler[],
  rank: ReadonlyMap<string, number>,
): [number, number][] {
  const equal = (who: number[]): [number, number][] => {
    const parts = splitEqual(home, who.length);
    return who.map((at, i) => [at, parts[i] ?? 0]);
  };
  switch (expense.splitMode) {
    case 'all_active_on_date': {
      const active = ordered.flatMap((t, i) => (isActiveOn(t, expense.expenseDate) ? [i] : []));
      return equal(active.length > 0 ? active : ordered.map((_, i) => i));
    }
    case 'equal_selected': {
      const who = [...new Set(expense.splits.flatMap((s) => rank.get(s.travelerId) ?? []))].sort(
        (a, b) => a - b,
      );
      return equal(who);
    }
    case 'exact_amounts':
      return exactShares(expense, home, rank);
  }
}

/** The fewest transfers that settle `nets`: the largest debtor pays the largest creditor first. */
export function minimizeTransfers(
  balances: readonly TripTravelerBalance[],
): TripSettlementTransfer[] {
  type Owing = [index: number, amount: number];
  const debtors = balances.flatMap((b, i): Owing[] =>
    b.netHomeMinor < 0 ? [[i, -b.netHomeMinor]] : [],
  );
  const creditors = balances.flatMap((b, i): Owing[] =>
    b.netHomeMinor > 0 ? [[i, b.netHomeMinor]] : [],
  );
  const byAmount = (a: Owing, b: Owing): number => b[1] - a[1] || a[0] - b[0];
  const transfers: TripSettlementTransfer[] = [];
  while (debtors.length > 0 && creditors.length > 0) {
    debtors.sort(byAmount);
    creditors.sort(byAmount);
    const debtor = debtors[0];
    const creditor = creditors[0];
    if (!debtor || !creditor) break;
    const [d, dAmount] = debtor;
    const [c, cAmount] = creditor;
    const from = balances[d];
    const to = balances[c];
    const pay = Math.min(dAmount, cAmount);
    if (!from || !to || pay === 0) break;
    transfers.push({
      fromTravelerId: from.travelerId,
      fromTravelerName: from.travelerName,
      toTravelerId: to.travelerId,
      toTravelerName: to.travelerName,
      amountHomeMinor: pay,
    });
    if (dAmount === pay) debtors.shift();
    else debtor[1] = dAmount - pay;
    if (cAmount === pay) creditors.shift();
    else creditor[1] = cAmount - pay;
  }
  return transfers;
}

/** The whole settlement of a trip. */
export function computeSettlement(
  settings: Pick<TripSettings, 'homeCurrency' | 'exchangeRates'>,
  travelers: readonly TripTraveler[],
  expenses: readonly TripExpense[],
): TripSettlementSummary {
  const ordered = [...travelers].sort(
    (a, b) => a.sortOrder - b.sortOrder || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
  );
  const rank = new Map(ordered.map((t, i) => [t.id, i]));
  const paid = ordered.map(() => 0);
  const owed = ordered.map(() => 0);
  const byCurrency = new Map<string, [number, number]>();
  const byCategory = new Map<TripExpense['category'], number>();
  const byDay = new Map<string, number>();
  const unmapped = new Set<string>();
  let total = 0;
  let unassigned = 0;
  const unassignedIds: string[] = [];
  for (const expense of expenses) {
    const code = expense.currency.toUpperCase();
    const sums = byCurrency.get(code) ?? [0, 0];
    byCurrency.set(code, sums);
    sums[0] += expense.amountMinor;
    const home = toHomeMinor(
      expense.amountMinor,
      code,
      settings.homeCurrency,
      settings.exchangeRates,
    );
    if (home === undefined) {
      unmapped.add(code);
      continue;
    }
    total += home;
    sums[1] += home;
    byCategory.set(expense.category, (byCategory.get(expense.category) ?? 0) + home);
    byDay.set(expense.expenseDate, (byDay.get(expense.expenseDate) ?? 0) + home);
    if (home === 0) continue;
    const payer = expense.paidByTravelerId ? rank.get(expense.paidByTravelerId) : undefined;
    const shares = sharesOf(expense, home, ordered, rank);
    if (payer !== undefined && shares.length > 0) {
      paid[payer] = (paid[payer] ?? 0) + home;
      for (const [at, share] of shares) owed[at] = (owed[at] ?? 0) + share;
    } else {
      unassigned += home;
      unassignedIds.push(expense.id);
    }
  }
  const balances: TripTravelerBalance[] = ordered.map((t, i) => ({
    travelerId: t.id,
    travelerName: t.name,
    paidHomeMinor: paid[i] ?? 0,
    owedHomeMinor: owed[i] ?? 0,
    netHomeMinor: (paid[i] ?? 0) - (owed[i] ?? 0),
  }));
  const sortedKeys = <K extends string>(map: Map<K, unknown>): K[] => [...map.keys()].sort();
  return {
    homeCurrency: settings.homeCurrency.toUpperCase(),
    totalHomeMinor: total,
    totalsByCurrency: sortedKeys(byCurrency).map((currency) => {
      const [amountMinor, homeMinor] = byCurrency.get(currency) ?? [0, 0];
      return { currency, amountMinor, homeMinor };
    }),
    totalsByCategory: sortedKeys(byCategory).map((category) => ({
      category,
      homeMinor: byCategory.get(category) ?? 0,
    })),
    totalsByDay: sortedKeys(byDay).map((dayDate) => ({
      dayDate,
      homeMinor: byDay.get(dayDate) ?? 0,
      activeTravelerCount: ordered.filter((t) => isActiveOn(t, dayDate)).length,
    })),
    travelerBalances: balances,
    transfers: minimizeTransfers(balances),
    unmappedCurrencies: [...unmapped].sort(),
    unassignedHomeMinor: unassigned,
    unassignedExpenseIds: unassignedIds,
  };
}

/**
 * The rates to a new home currency from those to the old one. A rate is how
 * much of the home currency one of another buys, so each is divided by the new
 * home's rate, and the old home's is one over it. Without a rate for the new
 * home none can be worked out: there are none, to be asked for again.
 */
export function rebasedRates(
  rates: Readonly<Record<string, number>>,
  from: string,
  to: string,
): Record<string, number> {
  if (from === to) return { ...rates };
  const pivot = rates[to];
  if (pivot === undefined || !(pivot > 0)) return {};
  const rounded = (rate: number): number => Number(rate.toPrecision(6));
  const next: Record<string, number> = { [from]: rounded(1 / pivot) };
  for (const [code, rate] of Object.entries(rates)) {
    if (code !== to && code !== from) next[code] = rounded(rate / pivot);
  }
  return next;
}
