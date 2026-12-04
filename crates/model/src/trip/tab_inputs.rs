//! Request bodies for Trip Tabs 2–3: bookings and expenses.

use serde::{Deserialize, Serialize};

use super::records::{TripBookingKind, TripExpenseCategory, TripExpenseSplitMode};
use super::validation::{
    TRIP_MAX_AMOUNT_MINOR, TRIP_MAX_CURRENCY_CHARS, TRIP_MAX_NOTE_CHARS, TRIP_MAX_SHORT_CHARS,
    TRIP_MAX_SPLITS_PER_EXPENSE, TRIP_MAX_TITLE_CHARS, check_amount, check_currency,
    check_date_time, check_file_ids, check_opt_date, check_required_text, check_sort_order,
    check_text, default_weight,
};
use crate::date_value::is_calendar_date;
use crate::geo::validate_optional_lat_lng;
use crate::refusal::{RefusalReason, Refusals};

/// Body for `POST .../bookings`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewTripBooking {
    /// Kind of booking.
    #[serde(default)]
    pub booking_kind: TripBookingKind,
    /// Provider name.
    pub provider: String,
    /// Optional flight/booking code.
    #[serde(default)]
    pub code_or_flight_no: String,
    /// Optional confirmation/PNR code.
    #[serde(default)]
    pub confirmation_no: String,
    /// Start date or datetime text.
    #[serde(default)]
    pub start_at: String,
    /// End date or datetime text.
    #[serde(default)]
    pub end_at: String,
    /// Origin or region.
    #[serde(default)]
    pub origin_or_region: String,
    /// Destination or street address.
    #[serde(default)]
    pub destination_or_address: String,
    /// Optional latitude.
    #[serde(default)]
    pub lat: Option<f64>,
    /// Optional longitude.
    #[serde(default)]
    pub lng: Option<f64>,
    /// Optional Google Place ID.
    #[serde(default)]
    pub google_place_id: Option<String>,
    /// Optional ISO country code.
    #[serde(default)]
    pub country_code: Option<String>,
    /// Terminal or room label.
    #[serde(default)]
    pub terminal_or_room: String,
    /// Baggage or pickup note.
    #[serde(default)]
    pub baggage_note: String,
    /// Guests or authorized drivers.
    #[serde(default)]
    pub guests_or_drivers: String,
    /// Optional total cost in minor currency units.
    #[serde(default)]
    pub total_cost_minor: Option<i64>,
    /// Optional currency code.
    #[serde(default)]
    pub currency: String,
    /// Optional free-cancellation deadline (`YYYY-MM-DD`).
    #[serde(default)]
    pub free_cancel_until: Option<String>,
    /// Cancellation policy note.
    #[serde(default)]
    pub policy_note: String,
    /// Attached voucher file IDs.
    #[serde(default)]
    pub file_ids: Vec<String>,
    /// Optional sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl NewTripBooking {
    /// Validates a new booking.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        check_required_text(
            &mut refused,
            "provider",
            &self.provider,
            TRIP_MAX_TITLE_CHARS,
        );
        check_booking_texts(&mut refused, self);
        validate_optional_lat_lng(&mut refused, "lat", "lng", self.lat, self.lng);
        check_opt_date(
            &mut refused,
            "freeCancelUntil",
            self.free_cancel_until.as_deref(),
        );
        if let Some(cost) = self.total_cost_minor {
            check_amount(&mut refused, "totalCostMinor", cost);
        }
        if !self.currency.is_empty() {
            check_currency(&mut refused, "currency", &self.currency);
        }
        check_file_ids(&mut refused, &self.file_ids);
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

fn check_booking_texts(refused: &mut Refusals, b: &NewTripBooking) {
    for (field, value, max) in [
        (
            "codeOrFlightNo",
            b.code_or_flight_no.as_str(),
            TRIP_MAX_SHORT_CHARS,
        ),
        (
            "confirmationNo",
            b.confirmation_no.as_str(),
            TRIP_MAX_SHORT_CHARS,
        ),
        (
            "originOrRegion",
            b.origin_or_region.as_str(),
            TRIP_MAX_TITLE_CHARS,
        ),
        (
            "destinationOrAddress",
            b.destination_or_address.as_str(),
            TRIP_MAX_NOTE_CHARS,
        ),
        (
            "terminalOrRoom",
            b.terminal_or_room.as_str(),
            TRIP_MAX_SHORT_CHARS,
        ),
        ("baggageNote", b.baggage_note.as_str(), TRIP_MAX_NOTE_CHARS),
        (
            "guestsOrDrivers",
            b.guests_or_drivers.as_str(),
            TRIP_MAX_TITLE_CHARS,
        ),
        ("policyNote", b.policy_note.as_str(), TRIP_MAX_NOTE_CHARS),
    ] {
        check_text(refused, field, value, max);
    }
    check_date_time(refused, "startAt", &b.start_at);
    check_date_time(refused, "endAt", &b.end_at);
    if let Some(pid) = &b.google_place_id {
        check_text(refused, "googlePlaceId", pid, TRIP_MAX_SHORT_CHARS);
    }
    if let Some(cc) = &b.country_code {
        check_text(refused, "countryCode", cc, TRIP_MAX_CURRENCY_CHARS);
    }
}

/// Body for `PATCH .../bookings/{bookingId}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripBookingPatch {
    /// Updated booking kind.
    #[serde(default)]
    pub booking_kind: Option<TripBookingKind>,
    /// Updated provider.
    #[serde(default)]
    pub provider: Option<String>,
    /// Updated code or flight number.
    #[serde(default)]
    pub code_or_flight_no: Option<String>,
    /// Updated confirmation number.
    #[serde(default)]
    pub confirmation_no: Option<String>,
    /// Updated start date/time.
    #[serde(default)]
    pub start_at: Option<String>,
    /// Updated end date/time.
    #[serde(default)]
    pub end_at: Option<String>,
    /// Updated origin or region.
    #[serde(default)]
    pub origin_or_region: Option<String>,
    /// Updated destination or address.
    #[serde(default)]
    pub destination_or_address: Option<String>,
    /// Updated latitude (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<f64>)]
    pub lat: Option<Option<f64>>,
    /// Updated longitude (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<f64>)]
    pub lng: Option<Option<f64>>,
    /// Updated Google Place ID (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub google_place_id: Option<Option<String>>,
    /// Updated country code (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub country_code: Option<Option<String>>,
    /// Updated terminal or room.
    #[serde(default)]
    pub terminal_or_room: Option<String>,
    /// Updated baggage note.
    #[serde(default)]
    pub baggage_note: Option<String>,
    /// Updated guests or drivers.
    #[serde(default)]
    pub guests_or_drivers: Option<String>,
    /// Updated total cost (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<i64>)]
    pub total_cost_minor: Option<Option<i64>>,
    /// Updated currency code.
    #[serde(default)]
    pub currency: Option<String>,
    /// Updated free-cancellation deadline (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub free_cancel_until: Option<Option<String>>,
    /// Updated policy note.
    #[serde(default)]
    pub policy_note: Option<String>,
    /// Updated attached file IDs.
    #[serde(default)]
    pub file_ids: Option<Vec<String>>,
    /// Updated sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl TripBookingPatch {
    /// Validates patched booking fields.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any supplied field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if let Some(provider) = &self.provider {
            check_required_text(&mut refused, "provider", provider, TRIP_MAX_TITLE_CHARS);
        }
        if let Some(deadline) = &self.free_cancel_until {
            check_opt_date(&mut refused, "freeCancelUntil", deadline.as_deref());
        }
        if let Some(Some(cost)) = self.total_cost_minor {
            check_amount(&mut refused, "totalCostMinor", cost);
        }
        if let Some(Some(lat)) = self.lat
            && (!lat.is_finite() || !(-90.0..=90.0).contains(&lat))
        {
            refused.refuse("lat", RefusalReason::Invalid, "lat must be -90..=90");
        }
        if let Some(Some(lng)) = self.lng
            && (!lng.is_finite() || !(-180.0..=180.0).contains(&lng))
        {
            refused.refuse("lng", RefusalReason::Invalid, "lng must be -180..=180");
        }
        if let Some(currency) = &self.currency
            && !currency.is_empty()
        {
            check_currency(&mut refused, "currency", currency);
        }
        if let Some(files) = &self.file_ids {
            check_file_ids(&mut refused, files);
        }
        check_booking_patch_texts(&mut refused, self);
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

fn check_booking_patch_texts(refused: &mut Refusals, b: &TripBookingPatch) {
    for (field, value, max) in [
        (
            "codeOrFlightNo",
            b.code_or_flight_no.as_deref(),
            TRIP_MAX_SHORT_CHARS,
        ),
        (
            "confirmationNo",
            b.confirmation_no.as_deref(),
            TRIP_MAX_SHORT_CHARS,
        ),
        (
            "originOrRegion",
            b.origin_or_region.as_deref(),
            TRIP_MAX_TITLE_CHARS,
        ),
        (
            "destinationOrAddress",
            b.destination_or_address.as_deref(),
            TRIP_MAX_NOTE_CHARS,
        ),
        (
            "terminalOrRoom",
            b.terminal_or_room.as_deref(),
            TRIP_MAX_SHORT_CHARS,
        ),
        (
            "baggageNote",
            b.baggage_note.as_deref(),
            TRIP_MAX_NOTE_CHARS,
        ),
        (
            "guestsOrDrivers",
            b.guests_or_drivers.as_deref(),
            TRIP_MAX_TITLE_CHARS,
        ),
        ("policyNote", b.policy_note.as_deref(), TRIP_MAX_NOTE_CHARS),
    ] {
        if let Some(text) = value {
            check_text(refused, field, text, max);
        }
    }
    if let Some(start) = &b.start_at {
        check_date_time(refused, "startAt", start);
    }
    if let Some(end) = &b.end_at {
        check_date_time(refused, "endAt", end);
    }
    if let Some(Some(pid)) = &b.google_place_id {
        check_text(refused, "googlePlaceId", pid, TRIP_MAX_SHORT_CHARS);
    }
    if let Some(Some(cc)) = &b.country_code {
        check_text(refused, "countryCode", cc, TRIP_MAX_CURRENCY_CHARS);
    }
}

/// Split input entry supplied on expense creation or patch.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripExpenseSplitInput {
    /// Traveler identifier.
    pub traveler_id: String,
    /// Share in minor units (used for `exact_amounts`; ignored or `0` for `equal_selected`).
    #[serde(default)]
    pub share_minor: i64,
    /// Optional positive weight (defaults to 1).
    #[serde(default = "default_weight")]
    pub weight: i32,
}

/// Body for `POST .../expenses`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewTripExpense {
    /// Calendar date of the expense (`YYYY-MM-DD`).
    pub expense_date: String,
    /// Spending category.
    #[serde(default)]
    pub category: TripExpenseCategory,
    /// Expense title.
    pub title: String,
    /// Optional traveler who paid.
    #[serde(default)]
    pub paid_by_traveler_id: Option<String>,
    /// Amount in minor currency units (`>= 0`).
    pub amount_minor: i64,
    /// Currency code (e.g. `"USD"`, `"KRW"`).
    pub currency: String,
    /// Split mode.
    #[serde(default)]
    pub split_mode: TripExpenseSplitMode,
    /// Explicit split participants for `equal_selected` / `exact_amounts`.
    #[serde(default)]
    pub splits: Vec<TripExpenseSplitInput>,
    /// Optional notes.
    #[serde(default)]
    pub notes: String,
    /// Attached receipt file IDs.
    #[serde(default)]
    pub file_ids: Vec<String>,
}

impl NewTripExpense {
    /// Validates an expense and its split configuration.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when date, amount, currency, or split totals are invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if !is_calendar_date(&self.expense_date) {
            refused.refuse(
                "expenseDate",
                RefusalReason::InvalidFormat,
                "expenseDate must be YYYY-MM-DD",
            );
        }
        check_required_text(&mut refused, "title", &self.title, TRIP_MAX_TITLE_CHARS);
        check_amount(&mut refused, "amountMinor", self.amount_minor);
        check_currency(&mut refused, "currency", &self.currency);
        if let Some(payer) = &self.paid_by_traveler_id
            && !crate::is_id(payer)
        {
            refused.refuse(
                "paidByTravelerId",
                RefusalReason::InvalidFormat,
                "paidByTravelerId must be a valid identifier",
            );
        }
        validate_expense_splits(
            &mut refused,
            self.split_mode,
            self.amount_minor,
            &self.splits,
        );
        check_text(&mut refused, "notes", &self.notes, TRIP_MAX_NOTE_CHARS);
        check_file_ids(&mut refused, &self.file_ids);
        refused.into_result()
    }
}

/// Validates expense split entries against `mode` and `amount_minor`.
pub fn validate_expense_splits(
    refused: &mut Refusals,
    mode: TripExpenseSplitMode,
    amount_minor: i64,
    splits: &[TripExpenseSplitInput],
) {
    if splits.len() > TRIP_MAX_SPLITS_PER_EXPENSE {
        refused.refuse(
            "splits",
            RefusalReason::TooLong,
            format!("at most {TRIP_MAX_SPLITS_PER_EXPENSE} split rows are allowed"),
        );
        return;
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut exact_sum: Option<i64> = Some(0);
    for split in splits {
        if !crate::is_id(&split.traveler_id) || !seen.insert(split.traveler_id.as_str()) {
            refused.refuse(
                "splits",
                RefusalReason::Invalid,
                "each split must name a distinct valid travelerId",
            );
            return;
        }
        if !(0..=TRIP_MAX_AMOUNT_MINOR).contains(&split.share_minor) || split.weight <= 0 {
            refused.refuse(
                "splits",
                RefusalReason::Invalid,
                format!(
                    "shareMinor must be between 0 and {TRIP_MAX_AMOUNT_MINOR} and weight must be >= 1"
                ),
            );
            return;
        }
        exact_sum = exact_sum.and_then(|sum| sum.checked_add(split.share_minor));
    }
    match mode {
        TripExpenseSplitMode::AllActiveOnDate => {}
        TripExpenseSplitMode::EqualSelected => {
            if splits.is_empty() {
                refused.refuse(
                    "splits",
                    RefusalReason::Required,
                    "equal_selected requires at least one participant in splits",
                );
            }
        }
        TripExpenseSplitMode::ExactAmounts => {
            if splits.is_empty() {
                refused.refuse(
                    "splits",
                    RefusalReason::Required,
                    "exact_amounts requires participant shares in splits",
                );
            } else if exact_sum != Some(amount_minor) {
                refused.refuse(
                    "splits",
                    RefusalReason::Invalid,
                    "exact_amounts shares must sum to amountMinor",
                );
            }
        }
    }
}

/// Body for `PATCH .../expenses/{expenseId}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripExpensePatch {
    /// Updated date (`YYYY-MM-DD`).
    #[serde(default)]
    pub expense_date: Option<String>,
    /// Updated category.
    #[serde(default)]
    pub category: Option<TripExpenseCategory>,
    /// Updated title.
    #[serde(default)]
    pub title: Option<String>,
    /// Updated payer (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub paid_by_traveler_id: Option<Option<String>>,
    /// Updated amount in minor currency units.
    #[serde(default)]
    pub amount_minor: Option<i64>,
    /// Updated currency code.
    #[serde(default)]
    pub currency: Option<String>,
    /// Updated split mode.
    #[serde(default)]
    pub split_mode: Option<TripExpenseSplitMode>,
    /// Replacement split list.
    #[serde(default)]
    pub splits: Option<Vec<TripExpenseSplitInput>>,
    /// Updated notes.
    #[serde(default)]
    pub notes: Option<String>,
    /// Updated receipt file IDs.
    #[serde(default)]
    pub file_ids: Option<Vec<String>>,
}

impl TripExpensePatch {
    /// Validates individually supplied patch fields (cross-field split checks run against stored state).
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any supplied field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if let Some(date) = &self.expense_date {
            check_opt_date(&mut refused, "expenseDate", Some(date));
        }
        if let Some(title) = &self.title {
            check_required_text(&mut refused, "title", title, TRIP_MAX_TITLE_CHARS);
        }
        if let Some(amount) = self.amount_minor {
            check_amount(&mut refused, "amountMinor", amount);
        }
        if let Some(currency) = &self.currency {
            check_currency(&mut refused, "currency", currency);
        }
        if let Some(Some(payer)) = &self.paid_by_traveler_id
            && !crate::is_id(payer)
        {
            refused.refuse(
                "paidByTravelerId",
                RefusalReason::InvalidFormat,
                "paidByTravelerId must be a valid identifier",
            );
        }
        if let Some(notes) = &self.notes {
            check_text(&mut refused, "notes", notes, TRIP_MAX_NOTE_CHARS);
        }
        if let Some(files) = &self.file_ids {
            check_file_ids(&mut refused, files);
        }
        refused.into_result()
    }
}
