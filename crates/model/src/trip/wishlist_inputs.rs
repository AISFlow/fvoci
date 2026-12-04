//! Request bodies for the Plan B wishlist: adding, changing and promoting an item, and
//! demoting a stop into it.

use serde::{Deserialize, Serialize};

use super::records::TripWishlistCategory;
use super::validation::{
    TRIP_MAX_CURRENCY_CHARS, TRIP_MAX_NOTE_CHARS, TRIP_MAX_SHORT_CHARS, TRIP_MAX_TITLE_CHARS,
    check_opt_clock, check_required_text, check_sort_order, check_text, check_url,
};
use crate::date_value::is_calendar_date;
use crate::geo::validate_optional_lat_lng;
use crate::refusal::{RefusalReason, Refusals};

/// Optional body for `POST .../stops/{stopId}/demote`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripStopDemoteRequest {
    /// Category to assign in the Plan B wishlist.
    #[serde(default)]
    pub category: TripWishlistCategory,
    /// Optional region label.
    #[serde(default)]
    pub region: String,
}

impl TripStopDemoteRequest {
    /// Validates the region label the demoted stop takes into the wishlist.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when `region` is too long or holds NUL.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        check_text(&mut refused, "region", &self.region, TRIP_MAX_SHORT_CHARS);
        refused.into_result()
    }
}

/// Body for `POST .../wishlist`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewTripWishlistItem {
    /// Candidate category.
    #[serde(default)]
    pub category: TripWishlistCategory,
    /// Region or city label.
    #[serde(default)]
    pub region: String,
    /// Place title.
    pub title: String,
    /// Optional Maps URL.
    #[serde(default)]
    pub maps_url: String,
    /// Optional latitude.
    #[serde(default)]
    pub lat: Option<f64>,
    /// Optional longitude.
    #[serde(default)]
    pub lng: Option<f64>,
    /// Optional formatted address.
    #[serde(default)]
    pub formatted_address: Option<String>,
    /// Optional Google Place ID.
    #[serde(default)]
    pub google_place_id: Option<String>,
    /// Optional ISO country code.
    #[serde(default)]
    pub country_code: Option<String>,
    /// Optional notes.
    #[serde(default)]
    pub notes: String,
    /// Optional sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl NewTripWishlistItem {
    /// Validates a new wishlist item.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        check_required_text(&mut refused, "title", &self.title, TRIP_MAX_TITLE_CHARS);
        check_text(&mut refused, "region", &self.region, TRIP_MAX_SHORT_CHARS);
        check_url(&mut refused, "mapsUrl", &self.maps_url);
        check_text(&mut refused, "notes", &self.notes, TRIP_MAX_NOTE_CHARS);
        validate_optional_lat_lng(&mut refused, "lat", "lng", self.lat, self.lng);
        check_place_texts(
            &mut refused,
            self.formatted_address.as_deref(),
            self.google_place_id.as_deref(),
            self.country_code.as_deref(),
        );
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

/// Body for `PATCH .../wishlist/{itemId}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripWishlistItemPatch {
    /// Updated category.
    #[serde(default)]
    pub category: Option<TripWishlistCategory>,
    /// Updated region.
    #[serde(default)]
    pub region: Option<String>,
    /// Updated title.
    #[serde(default)]
    pub title: Option<String>,
    /// Updated Maps URL.
    #[serde(default)]
    pub maps_url: Option<String>,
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
    /// Updated formatted address (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub formatted_address: Option<Option<String>>,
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
    /// Updated notes.
    #[serde(default)]
    pub notes: Option<String>,
    /// Updated sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl TripWishlistItemPatch {
    /// Validates patched wishlist fields.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any supplied field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if let Some(title) = &self.title {
            check_required_text(&mut refused, "title", title, TRIP_MAX_TITLE_CHARS);
        }
        if let Some(region) = &self.region {
            check_text(&mut refused, "region", region, TRIP_MAX_SHORT_CHARS);
        }
        if let Some(url) = &self.maps_url {
            check_url(&mut refused, "mapsUrl", url);
        }
        if let Some(notes) = &self.notes {
            check_text(&mut refused, "notes", notes, TRIP_MAX_NOTE_CHARS);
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
        check_place_texts(
            &mut refused,
            self.formatted_address.clone().flatten().as_deref(),
            self.google_place_id.clone().flatten().as_deref(),
            self.country_code.clone().flatten().as_deref(),
        );
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

/// Checks the place fields a wishlist item takes from a place search.
fn check_place_texts(
    refused: &mut Refusals,
    formatted_address: Option<&str>,
    google_place_id: Option<&str>,
    country_code: Option<&str>,
) {
    if let Some(addr) = formatted_address {
        check_text(refused, "formattedAddress", addr, TRIP_MAX_NOTE_CHARS);
    }
    if let Some(pid) = google_place_id {
        check_text(refused, "googlePlaceId", pid, TRIP_MAX_SHORT_CHARS);
    }
    if let Some(cc) = country_code {
        check_text(refused, "countryCode", cc, TRIP_MAX_CURRENCY_CHARS);
    }
}

/// Body for `POST .../wishlist/{itemId}/promote`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripWishlistPromoteRequest {
    /// Target calendar day (`YYYY-MM-DD`).
    pub day_date: String,
    /// Optional arrival time (`HH:MM`).
    #[serde(default)]
    pub arrive_time: Option<String>,
    /// Optional departure time (`HH:MM`).
    #[serde(default)]
    pub depart_time: Option<String>,
    /// Optional sort order within `dayDate`.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl TripWishlistPromoteRequest {
    /// Validates target day and optional times.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when `dayDate` or times are invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if !is_calendar_date(&self.day_date) {
            refused.refuse(
                "dayDate",
                RefusalReason::InvalidFormat,
                "dayDate must be YYYY-MM-DD",
            );
        }
        check_opt_clock(&mut refused, "arriveTime", self.arrive_time.as_deref());
        check_opt_clock(&mut refused, "departTime", self.depart_time.as_deref());
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}
