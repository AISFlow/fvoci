//! Request bodies for Trip settings, travelers, itinerary stops, day shifts, and Plan B wishlist.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::records::TripTransitMode;
use super::validation::{
    TRIP_MAX_CURRENCY_CHARS, TRIP_MAX_NOTE_CHARS, TRIP_MAX_POLYLINE_CHARS, TRIP_MAX_PRINCIPLES,
    TRIP_MAX_SHORT_CHARS, TRIP_MAX_TITLE_CHARS, check_currency, check_file_ids, check_opt_clock,
    check_opt_date, check_required_text, check_sort_order, check_text, check_url,
};
use crate::date_value::is_calendar_date;
use crate::geo::validate_optional_lat_lng;
use crate::refusal::{RefusalReason, Refusals};

/// Body for `PUT /api/v1/w/{workspaceId}/trips/{tripId}/settings`.
///
/// Omitted fields preserve their current stored values; passing an empty string `""` for
/// `startDate` or `endDate` clears that date.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripSettingsUpdate {
    /// Optional trip start date (`YYYY-MM-DD`, or `""` to clear).
    #[serde(default)]
    pub start_date: Option<String>,
    /// Optional trip end date (`YYYY-MM-DD`, or `""` to clear).
    #[serde(default)]
    pub end_date: Option<String>,
    /// Home settlement currency code (e.g. `"KRW"`).
    #[serde(default)]
    pub home_currency: Option<String>,
    /// Default spending currency code (e.g. `"USD"`).
    #[serde(default)]
    pub default_trip_currency: Option<String>,
    /// Exchange rates to home currency major units (`{"USD": 1380.0}`).
    #[serde(default)]
    pub exchange_rates: Option<BTreeMap<String, f64>>,
    /// Trip principles list.
    #[serde(default)]
    pub principles: Option<Vec<String>>,
    /// Whether external Google Maps API proxy calls are allowed for this trip.
    #[serde(default)]
    pub allow_external_geo: Option<bool>,
    /// Whether public share links hide expenses and settlement.
    #[serde(default)]
    pub share_hide_expenses: Option<bool>,
    /// Whether public share links redact sensitive notes, confirmations, and contacts.
    #[serde(default)]
    pub share_hide_sensitive_notes: Option<bool>,
}

impl TripSettingsUpdate {
    /// Validates dates, currency codes, exchange rates, and principles.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any field violates its constraints.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        let start = self.start_date.as_deref().filter(|s| !s.is_empty());
        let end = self.end_date.as_deref().filter(|s| !s.is_empty());
        check_opt_date(&mut refused, "startDate", start);
        check_opt_date(&mut refused, "endDate", end);
        if let (Some(start), Some(end)) = (start, end)
            && is_calendar_date(start)
            && is_calendar_date(end)
            && end < start
        {
            refused.refuse(
                "endDate",
                RefusalReason::Invalid,
                "endDate must be on or after startDate",
            );
        }
        if let Some(home) = &self.home_currency {
            check_currency(&mut refused, "homeCurrency", home);
        }
        if let Some(default_cur) = &self.default_trip_currency {
            check_currency(&mut refused, "defaultTripCurrency", default_cur);
        }
        if let Some(rates) = &self.exchange_rates {
            for (code, rate) in rates {
                check_currency(&mut refused, "exchangeRates", code);
                if !rate.is_finite() || *rate <= 0.0 || *rate > 1_000_000_000.0 {
                    refused.refuse(
                        "exchangeRates",
                        RefusalReason::Invalid,
                        "each exchange rate must be a finite positive number",
                    );
                    break;
                }
            }
        }
        if let Some(principles) = &self.principles {
            if principles.len() > TRIP_MAX_PRINCIPLES {
                refused.refuse(
                    "principles",
                    RefusalReason::TooLong,
                    format!("at most {TRIP_MAX_PRINCIPLES} principles are allowed"),
                );
            }
            for line in principles {
                check_text(&mut refused, "principles", line, TRIP_MAX_TITLE_CHARS);
            }
        }
        refused.into_result()
    }
}

/// Body for `POST .../travelers`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewTripTraveler {
    /// Traveler display name.
    pub name: String,
    /// Optional display order.
    #[serde(default)]
    pub sort_order: i32,
    /// Optional linked fvoci user identifier.
    #[serde(default)]
    pub user_id: Option<String>,
    /// Optional role label.
    #[serde(default)]
    pub role: String,
    /// Optional inclusive start date (`YYYY-MM-DD`).
    #[serde(default)]
    pub active_from: Option<String>,
    /// Optional inclusive end date (`YYYY-MM-DD`).
    #[serde(default)]
    pub active_until: Option<String>,
}

impl NewTripTraveler {
    /// Validates traveler fields and active date bounds.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        check_required_text(&mut refused, "name", &self.name, TRIP_MAX_TITLE_CHARS);
        check_text(&mut refused, "role", &self.role, TRIP_MAX_SHORT_CHARS);
        check_opt_date(&mut refused, "activeFrom", self.active_from.as_deref());
        check_opt_date(&mut refused, "activeUntil", self.active_until.as_deref());
        if let (Some(from), Some(until)) = (&self.active_from, &self.active_until)
            && is_calendar_date(from)
            && is_calendar_date(until)
            && until < from
        {
            refused.refuse(
                "activeUntil",
                RefusalReason::Invalid,
                "activeUntil must be on or after activeFrom",
            );
        }
        if let Some(uid) = &self.user_id
            && !crate::is_id(uid)
        {
            refused.refuse(
                "userId",
                RefusalReason::InvalidFormat,
                "userId must be a valid identifier",
            );
        }
        check_sort_order(&mut refused, Some(self.sort_order));
        refused.into_result()
    }
}

/// Body for `PATCH .../travelers/{travelerId}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripTravelerPatch {
    /// Updated display name.
    #[serde(default)]
    pub name: Option<String>,
    /// Updated sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
    /// Updated linked user identifier (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub user_id: Option<Option<String>>,
    /// Updated role label.
    #[serde(default)]
    pub role: Option<String>,
    /// Updated first active date (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub active_from: Option<Option<String>>,
    /// Updated last active date (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub active_until: Option<Option<String>>,
}

impl TripTravelerPatch {
    /// Validates patched traveler fields.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any supplied field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if let Some(name) = &self.name {
            check_required_text(&mut refused, "name", name, TRIP_MAX_TITLE_CHARS);
        }
        if let Some(role) = &self.role {
            check_text(&mut refused, "role", role, TRIP_MAX_SHORT_CHARS);
        }
        if let Some(from) = &self.active_from {
            check_opt_date(&mut refused, "activeFrom", from.as_deref());
        }
        if let Some(until) = &self.active_until {
            check_opt_date(&mut refused, "activeUntil", until.as_deref());
        }
        if let Some(Some(uid)) = &self.user_id
            && !crate::is_id(uid)
        {
            refused.refuse(
                "userId",
                RefusalReason::InvalidFormat,
                "userId must be a valid identifier",
            );
        }
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

/// Body for `POST .../stops`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewTripStop {
    /// Calendar day (`YYYY-MM-DD`).
    pub day_date: String,
    /// Optional position within `dayDate`.
    #[serde(default)]
    pub sort_order: Option<i32>,
    /// Stop title.
    pub title: String,
    /// Optional place name.
    #[serde(default)]
    pub place_name: String,
    /// Optional Maps URL (coordinates auto-extracted if `lat`/`lng` omitted).
    #[serde(default)]
    pub maps_url: String,
    /// Optional local arrival time (`HH:MM`).
    #[serde(default)]
    pub arrive_time: Option<String>,
    /// Optional local departure time (`HH:MM`).
    #[serde(default)]
    pub depart_time: Option<String>,
    /// Optional venue opening hours text.
    #[serde(default)]
    pub open_hours: String,
    /// Optional reservation time (`HH:MM`).
    #[serde(default)]
    pub reservation_time: Option<String>,
    /// Mode of travel for incoming leg.
    #[serde(default)]
    pub transit_mode: TripTransitMode,
    /// Incoming transit duration in minutes.
    #[serde(default)]
    pub transit_minutes: Option<i32>,
    /// Incoming leg distance in kilometers.
    #[serde(default)]
    pub distance_km: Option<f64>,
    /// Incoming route description.
    #[serde(default)]
    pub route_text: String,
    /// Incoming leg directions URL.
    #[serde(default)]
    pub transit_maps_url: String,
    /// Optional encoded road polyline.
    #[serde(default)]
    pub route_polyline: Option<String>,
    /// Optional WGS84 latitude.
    #[serde(default)]
    pub lat: Option<f64>,
    /// Optional WGS84 longitude.
    #[serde(default)]
    pub lng: Option<f64>,
    /// Optional formatted address.
    #[serde(default)]
    pub formatted_address: String,
    /// Optional Google Place ID.
    #[serde(default)]
    pub google_place_id: Option<String>,
    /// Optional country code.
    #[serde(default)]
    pub country_code: Option<String>,
    /// Optional IANA time zone.
    #[serde(default)]
    pub iana_tz: Option<String>,
    /// Optional elevation in meters.
    #[serde(default)]
    pub elevation_m: Option<i32>,
    /// Parking note.
    #[serde(default)]
    pub parking: String,
    /// Meal note.
    #[serde(default)]
    pub meal_note: String,
    /// Tips note.
    #[serde(default)]
    pub tips_note: String,
    /// Gas/EV charging note.
    #[serde(default)]
    pub gas_note: String,
    /// Weather note.
    #[serde(default)]
    pub weather_note: String,
    /// Weather forecast URL.
    #[serde(default)]
    pub weather_url: String,
    /// Attached container file IDs.
    #[serde(default)]
    pub file_ids: Vec<String>,
}

impl NewTripStop {
    /// Validates stop fields, coordinates, time formats, and lengths.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if !is_calendar_date(&self.day_date) {
            refused.refuse(
                "dayDate",
                RefusalReason::InvalidFormat,
                "dayDate must be YYYY-MM-DD",
            );
        }
        check_required_text(&mut refused, "title", &self.title, TRIP_MAX_TITLE_CHARS);
        check_text(
            &mut refused,
            "placeName",
            &self.place_name,
            TRIP_MAX_TITLE_CHARS,
        );
        check_url(&mut refused, "mapsUrl", &self.maps_url);
        check_opt_clock(&mut refused, "arriveTime", self.arrive_time.as_deref());
        check_opt_clock(&mut refused, "departTime", self.depart_time.as_deref());
        check_opt_clock(
            &mut refused,
            "reservationTime",
            self.reservation_time.as_deref(),
        );
        check_text(
            &mut refused,
            "openHours",
            &self.open_hours,
            TRIP_MAX_SHORT_CHARS,
        );
        if let Some(m) = self.transit_minutes
            && !(0..=10_080).contains(&m)
        {
            refused.refuse(
                "transitMinutes",
                RefusalReason::Invalid,
                "transitMinutes must be between 0 and 10080",
            );
        }
        if let Some(km) = self.distance_km
            && (!km.is_finite() || !(0.0..=50_000.0).contains(&km))
        {
            refused.refuse(
                "distanceKm",
                RefusalReason::Invalid,
                "distanceKm must be between 0 and 50000",
            );
        }
        validate_optional_lat_lng(&mut refused, "lat", "lng", self.lat, self.lng);
        check_stop_notes(&mut refused, self);
        check_file_ids(&mut refused, &self.file_ids);
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

fn check_stop_notes(refused: &mut Refusals, stop: &NewTripStop) {
    check_text(refused, "routeText", &stop.route_text, TRIP_MAX_TITLE_CHARS);
    check_url(refused, "transitMapsUrl", &stop.transit_maps_url);
    if let Some(poly) = &stop.route_polyline {
        check_text(refused, "routePolyline", poly, TRIP_MAX_POLYLINE_CHARS);
    }
    check_text(
        refused,
        "formattedAddress",
        &stop.formatted_address,
        TRIP_MAX_NOTE_CHARS,
    );
    if let Some(pid) = &stop.google_place_id {
        check_text(refused, "googlePlaceId", pid, TRIP_MAX_SHORT_CHARS);
    }
    if let Some(cc) = &stop.country_code {
        check_text(refused, "countryCode", cc, TRIP_MAX_CURRENCY_CHARS);
    }
    if let Some(tz) = &stop.iana_tz {
        check_text(refused, "ianaTz", tz, 80);
    }
    check_text(refused, "parking", &stop.parking, TRIP_MAX_NOTE_CHARS);
    check_text(refused, "mealNote", &stop.meal_note, TRIP_MAX_NOTE_CHARS);
    check_text(refused, "tipsNote", &stop.tips_note, TRIP_MAX_NOTE_CHARS);
    check_text(refused, "gasNote", &stop.gas_note, TRIP_MAX_NOTE_CHARS);
    check_text(
        refused,
        "weatherNote",
        &stop.weather_note,
        TRIP_MAX_NOTE_CHARS,
    );
    check_url(refused, "weatherUrl", &stop.weather_url);
}

/// Body for `PATCH .../stops/{stopId}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripStopPatch {
    /// Updated day (`YYYY-MM-DD`).
    #[serde(default)]
    pub day_date: Option<String>,
    /// Updated sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
    /// Updated title.
    #[serde(default)]
    pub title: Option<String>,
    /// Updated place name.
    #[serde(default)]
    pub place_name: Option<String>,
    /// Updated Maps URL.
    #[serde(default)]
    pub maps_url: Option<String>,
    /// Updated arrival time (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub arrive_time: Option<Option<String>>,
    /// Updated departure time (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub depart_time: Option<Option<String>>,
    /// Updated opening hours note.
    #[serde(default)]
    pub open_hours: Option<String>,
    /// Updated reservation time (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub reservation_time: Option<Option<String>>,
    /// Updated incoming transit mode.
    #[serde(default)]
    pub transit_mode: Option<TripTransitMode>,
    /// Updated incoming transit duration (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<i32>)]
    pub transit_minutes: Option<Option<i32>>,
    /// Updated incoming leg distance (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<f64>)]
    pub distance_km: Option<Option<f64>>,
    /// Updated route description.
    #[serde(default)]
    pub route_text: Option<String>,
    /// Updated directions URL.
    #[serde(default)]
    pub transit_maps_url: Option<String>,
    /// Updated encoded road polyline (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub route_polyline: Option<Option<String>>,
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
    /// Updated formatted address.
    #[serde(default)]
    pub formatted_address: Option<String>,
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
    /// Updated IANA time zone (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub iana_tz: Option<Option<String>>,
    /// Updated elevation (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<i32>)]
    pub elevation_m: Option<Option<i32>>,
    /// Updated parking note.
    #[serde(default)]
    pub parking: Option<String>,
    /// Updated meal note.
    #[serde(default)]
    pub meal_note: Option<String>,
    /// Updated tips note.
    #[serde(default)]
    pub tips_note: Option<String>,
    /// Updated gas note.
    #[serde(default)]
    pub gas_note: Option<String>,
    /// Updated weather note.
    #[serde(default)]
    pub weather_note: Option<String>,
    /// Updated weather URL.
    #[serde(default)]
    pub weather_url: Option<String>,
    /// Updated attached file IDs.
    #[serde(default)]
    pub file_ids: Option<Vec<String>>,
}

impl TripStopPatch {
    /// Validates patched fields on a stop.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any supplied field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if let Some(date) = &self.day_date {
            check_opt_date(&mut refused, "dayDate", Some(date));
        }
        if let Some(title) = &self.title {
            check_required_text(&mut refused, "title", title, TRIP_MAX_TITLE_CHARS);
        }
        if let Some(clock) = &self.arrive_time {
            check_opt_clock(&mut refused, "arriveTime", clock.as_deref());
        }
        if let Some(clock) = &self.depart_time {
            check_opt_clock(&mut refused, "departTime", clock.as_deref());
        }
        if let Some(clock) = &self.reservation_time {
            check_opt_clock(&mut refused, "reservationTime", clock.as_deref());
        }
        if let Some(Some(m)) = self.transit_minutes
            && !(0..=10_080).contains(&m)
        {
            refused.refuse(
                "transitMinutes",
                RefusalReason::Invalid,
                "transitMinutes must be between 0 and 10080",
            );
        }
        if let Some(Some(km)) = self.distance_km
            && (!km.is_finite() || !(0.0..=50_000.0).contains(&km))
        {
            refused.refuse(
                "distanceKm",
                RefusalReason::Invalid,
                "distanceKm must be between 0 and 50000",
            );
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
        if let Some(files) = &self.file_ids {
            check_file_ids(&mut refused, files);
        }
        check_patch_stop_texts(&mut refused, self);
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

fn check_patch_stop_texts(refused: &mut Refusals, p: &TripStopPatch) {
    for (field, value, limit) in [
        ("placeName", p.place_name.as_deref(), TRIP_MAX_TITLE_CHARS),
        ("openHours", p.open_hours.as_deref(), TRIP_MAX_SHORT_CHARS),
        ("routeText", p.route_text.as_deref(), TRIP_MAX_TITLE_CHARS),
        (
            "formattedAddress",
            p.formatted_address.as_deref(),
            TRIP_MAX_NOTE_CHARS,
        ),
        ("parking", p.parking.as_deref(), TRIP_MAX_NOTE_CHARS),
        ("mealNote", p.meal_note.as_deref(), TRIP_MAX_NOTE_CHARS),
        ("tipsNote", p.tips_note.as_deref(), TRIP_MAX_NOTE_CHARS),
        ("gasNote", p.gas_note.as_deref(), TRIP_MAX_NOTE_CHARS),
        (
            "weatherNote",
            p.weather_note.as_deref(),
            TRIP_MAX_NOTE_CHARS,
        ),
    ] {
        if let Some(text) = value {
            check_text(refused, field, text, limit);
        }
    }
    for (field, value) in [
        ("mapsUrl", p.maps_url.as_deref()),
        ("transitMapsUrl", p.transit_maps_url.as_deref()),
        ("weatherUrl", p.weather_url.as_deref()),
    ] {
        if let Some(url) = value {
            check_url(refused, field, url);
        }
    }
    if let Some(Some(poly)) = &p.route_polyline {
        check_text(refused, "routePolyline", poly, TRIP_MAX_POLYLINE_CHARS);
    }
    if let Some(Some(pid)) = &p.google_place_id {
        check_text(refused, "googlePlaceId", pid, TRIP_MAX_SHORT_CHARS);
    }
    if let Some(Some(cc)) = &p.country_code {
        check_text(refused, "countryCode", cc, TRIP_MAX_CURRENCY_CHARS);
    }
    if let Some(Some(tz)) = &p.iana_tz {
        check_text(refused, "ianaTz", tz, 80);
    }
}

/// Request for `POST .../days/{dayDate}/shift`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripDayShiftRequest {
    /// First stop on the day to shift; it and all following stops on that day are shifted.
    pub from_stop_id: String,
    /// Delta in minutes (positive to delay, negative to pull earlier; non-zero, `-720..=720`).
    pub delta_minutes: i32,
}

impl TripDayShiftRequest {
    /// Validates `fromStopId` and `deltaMinutes`.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when `fromStopId` is invalid or `deltaMinutes` is zero/out of range.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if !crate::is_id(&self.from_stop_id) {
            refused.refuse(
                "fromStopId",
                RefusalReason::InvalidFormat,
                "fromStopId must be a valid stop identifier",
            );
        }
        if self.delta_minutes == 0 || !(-720..=720).contains(&self.delta_minutes) {
            refused.refuse(
                "deltaMinutes",
                RefusalReason::Invalid,
                "deltaMinutes must be a non-zero integer between -720 and 720",
            );
        }
        refused.into_result()
    }
}

/// Result of `shiftTripDay`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripDayShiftResult {
    /// Calendar day that was shifted.
    pub day_date: String,
    /// Number of stops updated in the transaction.
    pub shifted_count: usize,
    /// Updated stops for `dayDate` in order.
    pub stops: Vec<super::records::TripStop>,
}
