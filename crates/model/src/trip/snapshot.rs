//! Composite snapshot and import summary responses for a Trip container.

use serde::{Deserialize, Serialize};

use super::records::{
    TripBooking, TripContact, TripExpense, TripPackingItem, TripSettings, TripStop, TripTask,
    TripTraveler, TripWishlistItem,
};
use crate::Container;
use crate::geo::TripGeoStatus;
use crate::trip_geo::TripDaySummary;
use crate::trip_settlement::TripSettlementSummary;

/// Full 4-tab state of a Trip container returned by `GET /api/v1/w/{workspaceId}/trips/{tripId}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripSnapshot {
    /// Underlying `Container` metadata (`kind == "trip"`).
    pub container: Container,
    /// Trip settings (dates, currencies, rates, principles, privacy toggles).
    pub settings: TripSettings,
    /// Travelers ordered by `(sortOrder, id)`.
    pub travelers: Vec<TripTraveler>,
    /// Computed per-day rollups (driving time, stay time, distance, fuel flag, TZ shift, Maps URL).
    pub days: Vec<TripDaySummary>,
    /// Stops ordered by `(dayDate, sortOrder, id)` with computed conflict and stay fields.
    pub stops: Vec<TripStop>,
    /// Plan B / candidate places ordered by `(sortOrder, id)`.
    pub wishlist: Vec<TripWishlistItem>,
    /// Bookings ordered by `(startAt, sortOrder, id)`.
    pub bookings: Vec<TripBooking>,
    /// Expenses ordered by `(expenseDate, createdAt, id)`.
    pub expenses: Vec<TripExpense>,
    /// Computed multi-currency totals, per-traveler balances, and minimal settlement transfers.
    pub settlement: TripSettlementSummary,
    /// Pre-departure tasks ordered by `(done, sortOrder, id)`.
    pub tasks: Vec<TripTask>,
    /// Packing checklist items ordered by `(scope, sortOrder, id)`.
    pub packing_items: Vec<TripPackingItem>,
    /// Emergency contacts ordered by `(needsInput DESC, sortOrder, id)`.
    pub contacts: Vec<TripContact>,
    /// Effective external geo proxy status for this trip.
    pub geo_status: TripGeoStatus,
}

/// Sanitized read-only 4-tab view returned over a public link (`GET /api/v1/shared/{containerId}/trip`).
///
/// Never triggers external Google Maps API calls, strips all fvoci user IDs, and honors
/// `shareHideExpenses` and `shareHideSensitiveNotes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SharedTripSnapshot {
    /// Sanitized container metadata (`createdBy`, `modifiedBy`, `workspaceId` cleared).
    pub container: Container,
    /// Trip settings with dates, currencies, principles, and active share redaction flags.
    pub settings: TripSettings,
    /// Travelers with `userId` always omitted.
    pub travelers: Vec<TripTraveler>,
    /// Computed per-day rollups and multi-stop Google Maps links using stored coordinates only.
    pub days: Vec<TripDaySummary>,
    /// Stops with stored coordinates and polylines; private notes redacted when configured.
    pub stops: Vec<TripStop>,
    /// Plan B wishlist; private notes redacted when configured.
    pub wishlist: Vec<TripWishlistItem>,
    /// Bookings; confirmation numbers and policies redacted when configured.
    pub bookings: Vec<TripBooking>,
    /// Expenses; empty when `settings.shareHideExpenses` is `true`.
    pub expenses: Vec<TripExpense>,
    /// Settlement summary; `None` when `settings.shareHideExpenses` is `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settlement: Option<TripSettlementSummary>,
    /// Pre-departure tasks; notes redacted when `shareHideSensitiveNotes` is `true`.
    pub tasks: Vec<TripTask>,
    /// Packing checklist items; notes redacted when `shareHideSensitiveNotes` is `true`.
    pub packing_items: Vec<TripPackingItem>,
    /// Contacts; phone/email/address/notes redacted when `shareHideSensitiveNotes` is `true`.
    pub contacts: Vec<TripContact>,
}

/// Counts of rows imported into each tab from an `.xlsx` workbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripImportCounts {
    /// Travelers created.
    pub travelers: usize,
    /// Itinerary stops created.
    pub stops: usize,
    /// Wishlist items created.
    pub wishlist: usize,
    /// Bookings created.
    pub bookings: usize,
    /// Expenses created.
    pub expenses: usize,
    /// Tasks created.
    pub tasks: usize,
    /// Packing items created.
    pub packing_items: usize,
    /// Contacts created.
    pub contacts: usize,
}

/// Response of `POST /api/v1/w/{workspaceId}/trips/import-xlsx`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripImportResult {
    /// Newly created `ContainerKind::Trip` container.
    pub container: Container,
    /// Counts of imported records per section.
    pub counts: TripImportCounts,
    /// Non-fatal warnings (e.g. skipped rows or unrecognized sheets).
    pub warnings: Vec<String>,
}
