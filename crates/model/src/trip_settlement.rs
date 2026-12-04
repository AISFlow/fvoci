//! Integer minor-unit multi-currency expense rollup and minimal-transfer settlement engine.
//!
//! All monetary amounts are kept in integer minor units (e.g., won for KRW/JPY, cents for
//! USD/EUR). Remainder minor units during equal splits are distributed deterministically
//! (`+1` to the earliest travelers by `(sortOrder, id)`) so every split sums strictly to
//! the converted expense total with zero rounding drift.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::trip::{
    TRIP_MAX_AMOUNT_MINOR, TripExpense, TripExpenseCategory, TripExpenseSplitMode, TripSettings,
    TripTraveler,
};

/// Spending totals for one original currency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripCurrencyTotal {
    /// ISO 4217 currency code.
    pub currency: String,
    /// Total spent in this currency's minor units.
    pub amount_minor: i64,
    /// Converted total in the trip's `homeCurrency` minor units.
    pub home_minor: i64,
}

/// Spending total for one expense category in home currency minor units.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripCategoryTotal {
    /// Expense category.
    pub category: TripExpenseCategory,
    /// Total spent in `homeCurrency` minor units.
    pub home_minor: i64,
}

/// Spending total for one calendar day with its active headcount.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripDayExpenseTotal {
    /// Calendar date (`YYYY-MM-DD`).
    pub day_date: String,
    /// Total spent on this date in `homeCurrency` minor units.
    pub home_minor: i64,
    /// Number of travelers active on `dayDate`.
    pub active_traveler_count: usize,
}

/// One traveler's paid, owed, and net balance in `homeCurrency` minor units.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripTravelerBalance {
    /// Traveler identifier.
    pub traveler_id: String,
    /// Traveler display name.
    pub traveler_name: String,
    /// Total paid by this traveler (home minor units).
    pub paid_home_minor: i64,
    /// Total owed by this traveler (home minor units).
    pub owed_home_minor: i64,
    /// `paidHomeMinor - owedHomeMinor` (`> 0` receives money, `< 0` owes money).
    pub net_home_minor: i64,
}

/// One directed transfer in the minimized settlement plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripSettlementTransfer {
    /// Debtor traveler identifier.
    pub from_traveler_id: String,
    /// Debtor traveler display name.
    pub from_traveler_name: String,
    /// Creditor traveler identifier.
    pub to_traveler_id: String,
    /// Creditor traveler display name.
    pub to_traveler_name: String,
    /// Transfer amount in `homeCurrency` minor units (`> 0`).
    pub amount_home_minor: i64,
}

/// Full multi-currency expense rollup and settlement plan for Tab 3.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripSettlementSummary {
    /// Trip settlement / home currency code (e.g. `"KRW"`).
    pub home_currency: String,
    /// Grand total across all convertible expenses in `homeCurrency` minor units.
    pub total_home_minor: i64,
    /// Totals grouped by original currency code.
    pub totals_by_currency: Vec<TripCurrencyTotal>,
    /// Totals grouped by expense category.
    pub totals_by_category: Vec<TripCategoryTotal>,
    /// Totals grouped by date with active headcount per date.
    pub totals_by_day: Vec<TripDayExpenseTotal>,
    /// Per-traveler paid, owed, and net balances ordered by `(sortOrder, id)`.
    pub traveler_balances: Vec<TripTravelerBalance>,
    /// Minimized directed settlement transfers (`<= travelers.len() - 1`).
    pub transfers: Vec<TripSettlementTransfer>,
    /// Distinct currency codes of the expenses left out of every home-currency total: no
    /// usable exchange rate, or an amount that converts to more than 10^15 minor units.
    pub unmapped_currencies: Vec<String>,
    /// Total of the expenses no traveler balance carries (`homeCurrency` minor units): no
    /// payer, or the payer or every sharer has been deleted from the trip.
    pub unassigned_home_minor: i64,
    /// Identifiers of the expenses counted in `unassignedHomeMinor`, in expense order.
    pub unassigned_expense_ids: Vec<String>,
}

/// Number of decimal places in minor units for an ISO 4217 currency code.
#[must_use]
pub fn currency_minor_exponent(code: &str) -> u32 {
    match code.to_ascii_uppercase().as_str() {
        "KRW" | "JPY" | "VND" | "CLP" | "ISK" | "PYG" | "UGX" | "RWF" | "HUF" => 0,
        "KWD" | "BHD" | "OMR" | "JOD" | "TND" => 3,
        _ => 2,
    }
}

/// Converts `amount_minor` in `currency` to integer minor units of `home_currency`
/// using `exchange_rates` (`1 major unit of currency = rate major units of home_currency`).
///
/// `None` when the currency has no usable rate, or when the converted amount is above
/// [`TRIP_MAX_AMOUNT_MINOR`]: the settlement then reports the expense's currency as
/// unmapped, so a trip's sums stay inside `i64` whatever its rates.
#[must_use]
pub fn convert_to_home_minor(
    amount_minor: i64,
    currency: &str,
    home_currency: &str,
    exchange_rates: &BTreeMap<String, f64>,
) -> Option<i64> {
    let src = currency.to_ascii_uppercase();
    let home = home_currency.to_ascii_uppercase();
    if src == home {
        return Some(amount_minor);
    }
    let rate = exchange_rates
        .get(&src)
        .or_else(|| exchange_rates.get(currency))
        .copied()?;
    if !rate.is_finite() || rate <= 0.0 {
        return None;
    }
    let src_scale = 10_f64.powi(i32::try_from(currency_minor_exponent(&src)).unwrap_or(2));
    let home_scale = 10_f64.powi(i32::try_from(currency_minor_exponent(&home)).unwrap_or(2));
    let home_minor = (i64_to_f64(amount_minor) / src_scale) * rate * home_scale;
    f64_to_rounded_i64(home_minor)
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "expense minor units fit cleanly in f64 during FX conversion"
)]
fn i64_to_f64(value: i64) -> f64 {
    value as f64
}

/// `value` rounded to an amount in minor units, or `None` when it is not finite or its
/// magnitude is above [`TRIP_MAX_AMOUNT_MINOR`], the most an expense may hold.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "result is finite and within TRIP_MAX_AMOUNT_MINOR, far inside i64, before rounding"
)]
fn f64_to_rounded_i64(value: f64) -> Option<i64> {
    if !value.is_finite() || value.abs() > i64_to_f64(TRIP_MAX_AMOUNT_MINOR) {
        return None;
    }
    Some(value.round() as i64)
}

/// Returns whether `traveler` is active on `day_date` (`YYYY-MM-DD`).
#[must_use]
pub fn is_traveler_active_on(traveler: &TripTraveler, day_date: &str) -> bool {
    let after_start = traveler
        .active_from
        .as_deref()
        .is_none_or(|from| day_date >= from);
    let before_end = traveler
        .active_until
        .as_deref()
        .is_none_or(|until| day_date <= until);
    after_start && before_end
}

/// Splits `total_minor` evenly across `count` shares with deterministic remainder distribution.
#[must_use]
pub fn split_equal_minor(total_minor: i64, count: usize) -> Vec<i64> {
    let Ok(n) = i64::try_from(count) else {
        return Vec::new();
    };
    if n <= 0 {
        return Vec::new();
    }
    let base = total_minor / n;
    let rem = total_minor % n;
    let step = if rem >= 0 { 1 } else { -1 };
    let rem_abs = usize::try_from(rem.abs()).unwrap_or(0);
    (0..count)
        .map(|i| if i < rem_abs { base + step } else { base })
        .collect()
}

/// Computes the complete multi-currency expense rollup and minimal-transfer settlement plan.
///
/// An expense enters the balances only when its payer is a traveler of the trip and at
/// least one traveler shares it: then the payer is credited exactly what its sharers are
/// charged, so the travelers' nets always sum to zero. One without a payer, or whose
/// payer or every sharer has been deleted, is counted in `unassignedHomeMinor` and named in
/// `unassignedExpenseIds` instead. `all_active_on_date` on a day nobody is active is shared
/// by every traveler.
#[must_use]
pub fn compute_trip_settlement(
    settings: &TripSettings,
    travelers: &[TripTraveler],
    expenses: &[TripExpense],
) -> TripSettlementSummary {
    let mut ordered_travelers: Vec<&TripTraveler> = travelers.iter().collect();
    ordered_travelers.sort_by(|a, b| {
        a.sort_order
            .cmp(&b.sort_order)
            .then_with(|| a.id.cmp(&b.id))
    });
    let rank: BTreeMap<&str, usize> = ordered_travelers
        .iter()
        .enumerate()
        .map(|(idx, t)| (t.id.as_str(), idx))
        .collect();
    let mut totals = Totals {
        paid: vec![0; ordered_travelers.len()],
        owed: vec![0; ordered_travelers.len()],
        ..Totals::default()
    };
    for expense in expenses {
        totals.add_expense(settings, expense, &ordered_travelers, &rank);
    }
    totals.into_summary(settings, &ordered_travelers)
}

/// The sums of [`compute_trip_settlement`], kept in `i128` so that no sum of a trip's
/// expenses leaves its range; each is clamped into `i64` once, at the end.
#[derive(Debug, Default)]
struct Totals {
    paid: Vec<i128>,
    owed: Vec<i128>,
    by_currency: BTreeMap<String, (i128, i128)>,
    by_category: BTreeMap<&'static str, (TripExpenseCategory, i128)>,
    by_day: BTreeMap<String, i128>,
    unmapped: BTreeSet<String>,
    total_home: i128,
    unassigned_home: i128,
    unassigned_ids: Vec<String>,
}

impl Totals {
    fn add_expense(
        &mut self,
        settings: &TripSettings,
        expense: &TripExpense,
        ordered_travelers: &[&TripTraveler],
        rank: &BTreeMap<&str, usize>,
    ) {
        let code = expense.currency.to_ascii_uppercase();
        let amount = i128::from(expense.amount_minor);
        let Some(home_minor) = convert_to_home_minor(
            expense.amount_minor,
            &code,
            &settings.home_currency,
            &settings.exchange_rates,
        ) else {
            self.unmapped.insert(code.clone());
            self.by_currency.entry(code).or_insert((0, 0)).0 += amount;
            return;
        };
        let home = i128::from(home_minor);
        self.total_home += home;
        let cur = self.by_currency.entry(code).or_insert((0, 0));
        cur.0 += amount;
        cur.1 += home;
        self.by_category
            .entry(expense.category.as_str())
            .or_insert((expense.category, 0))
            .1 += home;
        *self.by_day.entry(expense.expense_date.clone()).or_insert(0) += home;
        if home_minor == 0 {
            return;
        }
        let payer = expense
            .paid_by_traveler_id
            .as_deref()
            .and_then(|id| rank.get(id))
            .copied();
        let shares = expense_shares(expense, home_minor, ordered_travelers, rank);
        match payer {
            Some(payer) if !shares.is_empty() => {
                self.paid[payer] += home;
                for (idx, share) in shares {
                    self.owed[idx] += share;
                }
            }
            _ => {
                self.unassigned_home += home;
                self.unassigned_ids.push(expense.id.clone());
            }
        }
    }

    fn into_summary(
        self,
        settings: &TripSettings,
        ordered_travelers: &[&TripTraveler],
    ) -> TripSettlementSummary {
        let totals_by_day = build_day_totals(self.by_day, ordered_travelers);
        let nets: Vec<i128> = self
            .paid
            .iter()
            .zip(&self.owed)
            .map(|(paid, owed)| paid - owed)
            .collect();
        let traveler_balances =
            build_traveler_balances(ordered_travelers, &self.paid, &self.owed, &nets);
        let transfers = minimize_transfers(&traveler_balances, &nets);
        TripSettlementSummary {
            home_currency: settings.home_currency.to_ascii_uppercase(),
            total_home_minor: clamp_i64(self.total_home),
            totals_by_currency: self
                .by_currency
                .into_iter()
                .map(|(currency, (amount_minor, home_minor))| TripCurrencyTotal {
                    currency,
                    amount_minor: clamp_i64(amount_minor),
                    home_minor: clamp_i64(home_minor),
                })
                .collect(),
            totals_by_category: self
                .by_category
                .into_values()
                .map(|(category, home_minor)| TripCategoryTotal {
                    category,
                    home_minor: clamp_i64(home_minor),
                })
                .collect(),
            totals_by_day,
            traveler_balances,
            transfers,
            unmapped_currencies: self.unmapped.into_iter().collect(),
            unassigned_home_minor: clamp_i64(self.unassigned_home),
            unassigned_expense_ids: self.unassigned_ids,
        }
    }
}

/// `value` clamped into `i64`.
fn clamp_i64(value: i128) -> i64 {
    i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX })
}

fn build_traveler_balances(
    ordered_travelers: &[&TripTraveler],
    paid: &[i128],
    owed: &[i128],
    nets: &[i128],
) -> Vec<TripTravelerBalance> {
    ordered_travelers
        .iter()
        .enumerate()
        .map(|(idx, t)| TripTravelerBalance {
            traveler_id: t.id.clone(),
            traveler_name: t.name.clone(),
            paid_home_minor: clamp_i64(paid[idx]),
            owed_home_minor: clamp_i64(owed[idx]),
            net_home_minor: clamp_i64(nets[idx]),
        })
        .collect()
}

fn build_day_totals(
    by_day: BTreeMap<String, i128>,
    ordered_travelers: &[&TripTraveler],
) -> Vec<TripDayExpenseTotal> {
    by_day
        .into_iter()
        .map(|(day_date, home_minor)| {
            let active_traveler_count = ordered_travelers
                .iter()
                .filter(|t| is_traveler_active_on(t, &day_date))
                .count();
            TripDayExpenseTotal {
                day_date,
                home_minor: clamp_i64(home_minor),
                active_traveler_count,
            }
        })
        .collect()
}

/// What each traveler is charged of `home_minor`, by rank: the shares sum to `home_minor`
/// exactly, or the list is empty when no traveler of the trip shares the expense.
fn expense_shares(
    expense: &TripExpense,
    home_minor: i64,
    ordered_travelers: &[&TripTraveler],
    rank: &BTreeMap<&str, usize>,
) -> Vec<(usize, i128)> {
    let equal = |participants: Vec<usize>| -> Vec<(usize, i128)> {
        let shares = split_equal_minor(home_minor, participants.len());
        participants
            .into_iter()
            .zip(shares.into_iter().map(i128::from))
            .collect()
    };
    match expense.split_mode {
        TripExpenseSplitMode::AllActiveOnDate => {
            let active: Vec<usize> = ordered_travelers
                .iter()
                .enumerate()
                .filter(|(_, t)| is_traveler_active_on(t, &expense.expense_date))
                .map(|(idx, _)| idx)
                .collect();
            if active.is_empty() {
                equal((0..ordered_travelers.len()).collect())
            } else {
                equal(active)
            }
        }
        TripExpenseSplitMode::EqualSelected => {
            let mut participants: Vec<usize> = expense
                .splits
                .iter()
                .filter_map(|s| rank.get(s.traveler_id.as_str()).copied())
                .collect();
            participants.sort_unstable();
            participants.dedup();
            equal(participants)
        }
        TripExpenseSplitMode::ExactAmounts => exact_shares(expense, home_minor, rank),
    }
}

/// Spreads `home_minor` over the exact shares of the travelers still in the trip, in
/// proportion to them, by the largest remainder (ties to the lower rank).
fn exact_shares(
    expense: &TripExpense,
    home_minor: i64,
    rank: &BTreeMap<&str, usize>,
) -> Vec<(usize, i128)> {
    let mut rows: Vec<(usize, i128)> = expense
        .splits
        .iter()
        .filter_map(|s| {
            Some((
                *rank.get(s.traveler_id.as_str())?,
                i128::from(s.share_minor.max(0)),
            ))
        })
        .collect();
    rows.sort_by_key(|&(idx, _)| idx);
    let total_src: i128 = rows.iter().map(|&(_, s)| s).sum();
    if total_src <= 0 {
        return Vec::new();
    }
    let home = i128::from(home_minor);
    let mut allocated = 0_i128;
    let mut shares: Vec<(usize, i128, i128)> = Vec::with_capacity(rows.len());
    for (idx, src_share) in rows {
        let num = home * src_share;
        let floor = num / total_src;
        allocated += floor;
        shares.push((idx, floor, num % total_src));
    }
    let mut leftover = home - allocated;
    shares.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    for entry in &mut shares {
        if leftover <= 0 {
            break;
        }
        entry.1 += 1;
        leftover -= 1;
    }
    shares
        .into_iter()
        .map(|(idx, share, _)| (idx, share))
        .collect()
}

/// The fewest transfers that settle `nets` (by rank, as `balances`), largest debtor to
/// largest creditor first. The nets are the unclamped `i128` ones and the amounts are held
/// as magnitudes (`u128`), so no input negates or overflows; an amount is clamped into
/// `i64` only where it is written out.
fn minimize_transfers(
    balances: &[TripTravelerBalance],
    nets: &[i128],
) -> Vec<TripSettlementTransfer> {
    let mut debtors: Vec<(usize, u128)> = nets
        .iter()
        .enumerate()
        .filter(|(_, net)| **net < 0)
        .map(|(idx, net)| (idx, net.unsigned_abs()))
        .collect();
    let mut creditors: Vec<(usize, u128)> = nets
        .iter()
        .enumerate()
        .filter(|(_, net)| **net > 0)
        .map(|(idx, net)| (idx, net.unsigned_abs()))
        .collect();

    let mut transfers = Vec::new();
    while !debtors.is_empty() && !creditors.is_empty() {
        debtors.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        creditors.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let (d_idx, d_amt) = debtors[0];
        let (c_idx, c_amt) = creditors[0];
        let pay = d_amt.min(c_amt);
        if pay == 0 {
            break;
        }
        transfers.push(TripSettlementTransfer {
            from_traveler_id: balances[d_idx].traveler_id.clone(),
            from_traveler_name: balances[d_idx].traveler_name.clone(),
            to_traveler_id: balances[c_idx].traveler_id.clone(),
            to_traveler_name: balances[c_idx].traveler_name.clone(),
            amount_home_minor: i64::try_from(pay).unwrap_or(i64::MAX),
        });
        if d_amt == pay {
            debtors.remove(0);
        } else {
            debtors[0].1 = d_amt - pay;
        }
        if c_amt == pay {
            creditors.remove(0);
        } else {
            creditors[0].1 = c_amt - pay;
        }
    }
    transfers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trip::TripExpenseSplit;

    fn traveler(id: &str, order: i32, from: Option<&str>, until: Option<&str>) -> TripTraveler {
        TripTraveler {
            id: id.to_owned(),
            sort_order: order,
            name: id.to_owned(),
            active_from: from.map(str::to_owned),
            active_until: until.map(str::to_owned),
            ..TripTraveler::default()
        }
    }

    #[test]
    fn multi_currency_headcount_changes_4_to_3_to_2_settle_exactly() {
        let mut rates = BTreeMap::new();
        rates.insert("USD".to_owned(), 1380.0);
        let settings = TripSettings {
            home_currency: "KRW".to_owned(),
            default_trip_currency: "USD".to_owned(),
            exchange_rates: rates,
            ..TripSettings::default()
        };
        // 4 travelers on Day 1, 3 on Day 2 (D leaves after Day 1), 2 on Day 3 (C leaves after Day 2).
        let travelers = vec![
            traveler("A", 0, Some("2026-07-01"), Some("2026-07-03")),
            traveler("B", 1, Some("2026-07-01"), Some("2026-07-03")),
            traveler("C", 2, Some("2026-07-01"), Some("2026-07-02")),
            traveler("D", 3, Some("2026-07-01"), Some("2026-07-01")),
        ];
        let expenses = vec![
            // Day 1 (4 active): $100.00 = 138,000 KRW paid by A -> 34,500 each
            TripExpense {
                id: "e1".to_owned(),
                expense_date: "2026-07-01".to_owned(),
                category: TripExpenseCategory::Food,
                title: "Day 1 Dinner".to_owned(),
                paid_by_traveler_id: Some("A".to_owned()),
                amount_minor: 10_000,
                currency: "USD".to_owned(),
                split_mode: TripExpenseSplitMode::AllActiveOnDate,
                ..TripExpense::default()
            },
            // Day 2 (3 active: A, B, C): 100,000 KRW paid by B -> 33,334 + 33,333 + 33,333
            TripExpense {
                id: "e2".to_owned(),
                expense_date: "2026-07-02".to_owned(),
                category: TripExpenseCategory::Lodging,
                title: "Day 2 Motel".to_owned(),
                paid_by_traveler_id: Some("B".to_owned()),
                amount_minor: 100_000,
                currency: "KRW".to_owned(),
                split_mode: TripExpenseSplitMode::AllActiveOnDate,
                ..TripExpense::default()
            },
            // Day 3 (2 active: A, B): $50.00 = 69,000 KRW paid by A -> 34,500 each
            TripExpense {
                id: "e3".to_owned(),
                expense_date: "2026-07-03".to_owned(),
                category: TripExpenseCategory::Transport,
                title: "Day 3 Fuel".to_owned(),
                paid_by_traveler_id: Some("A".to_owned()),
                amount_minor: 5_000,
                currency: "USD".to_owned(),
                split_mode: TripExpenseSplitMode::AllActiveOnDate,
                ..TripExpense::default()
            },
        ];

        let summary = compute_trip_settlement(&settings, &travelers, &expenses);
        assert_eq!(summary.total_home_minor, 307_000, "grand total KRW");
        assert_eq!(summary.totals_by_day.len(), 3, "three days");
        assert_eq!(
            summary.totals_by_day[0].active_traveler_count, 4,
            "day 1: 4"
        );
        assert_eq!(
            summary.totals_by_day[1].active_traveler_count, 3,
            "day 2: 3"
        );
        assert_eq!(
            summary.totals_by_day[2].active_traveler_count, 2,
            "day 3: 2"
        );

        let sum_net: i64 = summary
            .traveler_balances
            .iter()
            .map(|b| b.net_home_minor)
            .sum();
        assert_eq!(sum_net, 0, "net balances sum strictly to zero");
        let sum_owed: i64 = summary
            .traveler_balances
            .iter()
            .map(|b| b.owed_home_minor)
            .sum();
        assert_eq!(sum_owed, 307_000, "zero rounding drift");

        // A owed: 34500 + 33334 + 34500 = 102334; paid 207000 -> net +104666
        // B owed: 34500 + 33333 + 34500 = 102333; paid 100000 -> net -2333
        // C owed: 34500 + 33333 = 67833; paid 0 -> net -67833
        // D owed: 34500; paid 0 -> net -34500
        assert_eq!(
            summary.traveler_balances[0].net_home_minor, 104_666,
            "A net"
        );
        assert_eq!(summary.traveler_balances[1].net_home_minor, -2_333, "B net");
        assert_eq!(
            summary.traveler_balances[2].net_home_minor, -67_833,
            "C net"
        );
        assert_eq!(
            summary.traveler_balances[3].net_home_minor, -34_500,
            "D net"
        );

        assert!(
            summary.transfers.len() < travelers.len(),
            "minimal transfers <= N-1"
        );
        let transfer_sum: i64 = summary.transfers.iter().map(|t| t.amount_home_minor).sum();
        assert_eq!(transfer_sum, 104_666, "transfers settle A exactly");
    }

    #[test]
    fn exact_amounts_foreign_currency_uses_largest_remainder_with_zero_drift() {
        let mut rates = BTreeMap::new();
        rates.insert("USD".to_owned(), 1333.0);
        let settings = TripSettings {
            home_currency: "KRW".to_owned(),
            exchange_rates: rates,
            ..TripSettings::default()
        };
        let travelers = vec![
            traveler("A", 0, None, None),
            traveler("B", 1, None, None),
            traveler("C", 2, None, None),
        ];
        let expense = TripExpense {
            id: "e1".to_owned(),
            expense_date: "2026-07-01".to_owned(),
            paid_by_traveler_id: Some("A".to_owned()),
            amount_minor: 100, // $1.00 = 1333 KRW
            currency: "USD".to_owned(),
            split_mode: TripExpenseSplitMode::ExactAmounts,
            splits: vec![
                TripExpenseSplit {
                    traveler_id: "A".to_owned(),
                    share_minor: 33,
                    weight: 1,
                },
                TripExpenseSplit {
                    traveler_id: "B".to_owned(),
                    share_minor: 33,
                    weight: 1,
                },
                TripExpenseSplit {
                    traveler_id: "C".to_owned(),
                    share_minor: 34,
                    weight: 1,
                },
            ],
            ..TripExpense::default()
        };
        let summary = compute_trip_settlement(&settings, &travelers, &[expense]);
        assert_eq!(summary.total_home_minor, 1333, "home total");
        let owed_sum: i64 = summary
            .traveler_balances
            .iter()
            .map(|b| b.owed_home_minor)
            .sum();
        assert_eq!(owed_sum, 1333, "exact sum preserved");
    }
}

#[cfg(test)]
mod conservation;
