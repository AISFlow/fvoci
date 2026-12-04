//! Organization-level Google Maps Platform proxy settings and trip geo proxy wire types.
//!
//! Plaintext API keys are never returned or logged: organization settings report only
//! whether a sealed key is stored, its masked suffix hint, and which key source applies.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::refusal::{RefusalReason, Refusals};

/// Maximum length accepted for a Google Maps Platform API key.
pub const GEO_MAX_API_KEY_CHARS: usize = 512;

/// Number of trailing characters shown after an ellipsis for a stored API key hint.
pub const GEO_KEY_HINT_CHARS: usize = 4;

/// Maximum length of a places search query or raw location string.
pub const GEO_MAX_QUERY_CHARS: usize = 500;

/// Maximum length of an optional BCP 47 language code for places search.
pub const GEO_MAX_LANGUAGE_CHARS: usize = 35;

/// Maximum length of an optional ISO 3166-1 alpha-2 region bias code.
pub const GEO_MAX_REGION_CHARS: usize = 8;

/// Maximum number of places returned by one places text search.
pub const GEO_MAX_PLACES_RESULTS: usize = 10;

/// Returns whether `text` is a valid header/query-safe API key (1..=[`GEO_MAX_API_KEY_CHARS`]
/// printable ASCII characters with no whitespace).
#[must_use]
pub fn is_geo_api_key(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= GEO_MAX_API_KEY_CHARS
        && text.chars().all(|c| c.is_ascii_graphic())
}

/// Formats the masked suffix hint (`…abcd`) for a stored Google Maps API key.
#[must_use]
pub fn geo_key_hint(key: &str) -> String {
    let count = key.chars().count();
    if count < 4 * GEO_KEY_HINT_CHARS {
        return "…".to_owned();
    }
    let tail: String = key.chars().skip(count - GEO_KEY_HINT_CHARS).collect();
    format!("…{tail}")
}

/// Whose Google Maps API key a request uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GeoKeySource {
    /// The organization's own BYOK key, stored AES-256-GCM sealed.
    Org,
    /// The server operator's `FVOCI_GOOGLE_MAPS_API_KEY`.
    Operator,
    /// No key configured.
    None,
}

/// Organization Google Maps geo proxy settings as administrators inspect them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OrgGeoSettingsView {
    /// Whether external Google Maps API proxy calls are enabled for this organization.
    pub enabled: bool,
    /// Whether the organization has stored its own sealed API key.
    pub has_org_api_key: bool,
    /// Masked trailing characters of the stored key (`…abcd`); empty when none is stored.
    pub key_hint: String,
    /// Whether the server operator configured `FVOCI_GOOGLE_MAPS_API_KEY`.
    pub operator_key_available: bool,
    /// Active key source used when a trip invokes the geo proxy.
    pub effective_source: GeoKeySource,
    /// Last modification timestamp in milliseconds since the Unix epoch; `0` if never set.
    pub updated_at: i64,
}

/// Request payload for `PUT /api/v1/org/{orgId}/geo-settings`.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrgGeoSettingsChange {
    /// Whether external Google Maps API proxy calls are enabled for the organization.
    pub enabled: bool,
    /// Optional new Google Maps API key to seal and store; omit to keep the current key.
    #[serde(default)]
    #[schema(nullable = false, max_length = 512)]
    pub api_key: Option<String>,
    /// Set to `true` to remove the stored organization key; cannot be paired with `apiKey`.
    #[serde(default)]
    pub clear_api_key: bool,
}

impl OrgGeoSettingsChange {
    /// Validates the requested organization geo settings change.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when `apiKey` is blank, too long, has invalid characters,
    /// or is combined with `clearApiKey: true`.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if let Some(key) = &self.api_key {
            let reason = if key.trim().is_empty() {
                Some(RefusalReason::Required)
            } else if key.len() > GEO_MAX_API_KEY_CHARS {
                Some(RefusalReason::TooLong)
            } else if !is_geo_api_key(key) {
                Some(RefusalReason::InvalidCharacters)
            } else {
                None
            };
            if let Some(reason) = reason {
                refused.refuse(
                    "apiKey",
                    reason,
                    format!(
                        "apiKey must be 1 to {GEO_MAX_API_KEY_CHARS} printable ASCII characters \
                         without spaces"
                    ),
                );
            }
            if self.clear_api_key {
                refused.refuse(
                    "clearApiKey",
                    RefusalReason::Invalid,
                    "clearApiKey cannot be set together with apiKey",
                );
            }
        }
        refused.into_result()
    }
}

impl fmt::Debug for OrgGeoSettingsChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OrgGeoSettingsChange")
            .field("enabled", &self.enabled)
            .field("sets_api_key", &self.api_key.is_some())
            .field("clear_api_key", &self.clear_api_key)
            .finish()
    }
}

/// Effective geo proxy availability reported inside a trip snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripGeoStatus {
    /// Whether this trip allows external Google Maps proxy requests.
    pub external_geo_allowed: bool,
    /// Whether the server operator configured a fallback API key.
    pub operator_key_available: bool,
    /// Effective API key source for this trip's organization.
    pub effective_source: GeoKeySource,
}

/// Request for offline URL or coordinate parsing (`POST .../geo/parse-location`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripLocationParseRequest {
    /// Google Maps URL, Apple Maps URL, decimal coordinates, or DMS coordinates.
    #[schema(max_length = 500)]
    pub text: String,
}

impl TripLocationParseRequest {
    /// Validates the input string.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when `text` is empty, holds NUL, or exceeds [`GEO_MAX_QUERY_CHARS`].
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        let trimmed = self.text.trim();
        if trimmed.is_empty() {
            refused.refuse("text", RefusalReason::Required, "text is required");
        } else if trimmed.chars().count() > GEO_MAX_QUERY_CHARS {
            refused.refuse(
                "text",
                RefusalReason::TooLong,
                format!("text must be at most {GEO_MAX_QUERY_CHARS} characters"),
            );
        } else if trimmed.contains('\0') {
            refused.refuse(
                "text",
                RefusalReason::InvalidCharacters,
                "text cannot contain NUL characters",
            );
        }
        refused.into_result()
    }
}

/// How an offline coordinate parse extracted coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TripLocationSource {
    /// Parsed from a Google Maps URL.
    GoogleMapsUrl,
    /// Parsed from an Apple Maps URL.
    AppleMapsUrl,
    /// Parsed from decimal latitude/longitude text.
    DecimalCoords,
    /// Parsed from degrees-minutes-seconds (DMS) coordinates.
    DmsCoords,
}

/// Extracted coordinates and optional human label from [`TripLocationParseRequest`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripParsedLocation {
    /// Latitude in WGS84 degrees (`-90.0..=90.0`).
    pub lat: f64,
    /// Longitude in WGS84 degrees (`-180.0..=180.0`).
    pub lng: f64,
    /// Optional place label extracted from the URL path or query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Which syntax matched.
    pub source: TripLocationSource,
}

/// Request for server-proxied Google Places Text Search (`POST .../geo/places-search`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripPlacesSearchRequest {
    /// Free-text place query (e.g. `"Grand Canyon South Rim"`).
    #[schema(max_length = 500)]
    pub query: String,
    /// Optional BCP 47 language code (e.g. `"ko"`, `"en"`).
    #[serde(default)]
    #[schema(nullable = false, max_length = 35)]
    pub language_code: Option<String>,
    /// Optional ISO 3166-1 alpha-2 region code (e.g. `"US"`, `"KR"`).
    #[serde(default)]
    #[schema(nullable = false, max_length = 8)]
    pub region_code: Option<String>,
    /// Optional latitude bias (`-90..=90`); must be paired with `biasLng`.
    #[serde(default)]
    pub bias_lat: Option<f64>,
    /// Optional longitude bias (`-180..=180`); must be paired with `biasLat`.
    #[serde(default)]
    pub bias_lng: Option<f64>,
}

impl TripPlacesSearchRequest {
    /// Validates query length, optional locale codes, and optional coordinate bias.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        let query = self.query.trim();
        if query.is_empty() {
            refused.refuse("query", RefusalReason::Required, "query is required");
        } else if query.chars().count() > GEO_MAX_QUERY_CHARS {
            refused.refuse(
                "query",
                RefusalReason::TooLong,
                format!("query must be at most {GEO_MAX_QUERY_CHARS} characters"),
            );
        } else if query.contains('\0') {
            refused.refuse(
                "query",
                RefusalReason::InvalidCharacters,
                "query cannot contain NUL characters",
            );
        }
        if let Some(lang) = &self.language_code
            && (lang.len() > GEO_MAX_LANGUAGE_CHARS
                || !lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        {
            refused.refuse(
                "languageCode",
                RefusalReason::InvalidFormat,
                "languageCode must be an ASCII BCP 47 tag",
            );
        }
        if let Some(region) = &self.region_code
            && (region.len() > GEO_MAX_REGION_CHARS
                || !region.chars().all(|c| c.is_ascii_alphabetic()))
        {
            refused.refuse(
                "regionCode",
                RefusalReason::InvalidFormat,
                "regionCode must be an ASCII region code",
            );
        }
        validate_optional_lat_lng(
            &mut refused,
            "biasLat",
            "biasLng",
            self.bias_lat,
            self.bias_lng,
        );
        refused.into_result()
    }
}

/// One candidate returned by `searchTripPlaces`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripPlaceCandidate {
    /// Display name of the place.
    pub title: String,
    /// Full formatted postal address.
    pub formatted_address: String,
    /// WGS84 latitude.
    pub lat: f64,
    /// WGS84 longitude.
    pub lng: f64,
    /// Stable Google Place ID.
    pub google_place_id: String,
    /// ISO 3166-1 alpha-2 country code if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country_code: Option<String>,
    /// IANA time zone identifier if returned by Google Places.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iana_tz: Option<String>,
    /// Regular opening hours summary text if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_hours: Option<String>,
}

/// Response of `searchTripPlaces`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripPlacesSearchResponse {
    /// Matching places from Google Places API (New).
    pub places: Vec<TripPlaceCandidate>,
}

/// A geographic point (`lat`, `lng`) used in route computation requests.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeoPoint {
    /// Latitude in WGS84 degrees (`-90..=90`).
    pub lat: f64,
    /// Longitude in WGS84 degrees (`-180..=180`).
    pub lng: f64,
}

/// Request for `POST .../geo/compute-route`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripComputeRouteRequest {
    /// Starting coordinate.
    pub origin: GeoPoint,
    /// Destination coordinate.
    pub destination: GeoPoint,
    /// Mode of travel (`drive`, `walk`, `transit`, `flight`, `ferry`, `none`).
    pub transit_mode: crate::TripTransitMode,
}

impl TripComputeRouteRequest {
    /// Validates both origin and destination coordinates.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when coordinates are non-finite or out of WGS84 bounds.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        validate_lat_lng(&mut refused, "origin", self.origin.lat, self.origin.lng);
        validate_lat_lng(
            &mut refused,
            "destination",
            self.destination.lat,
            self.destination.lng,
        );
        refused.into_result()
    }
}

/// Which backend computed a route estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TripRouteSource {
    /// Returned by Google Routes API via the server proxy.
    GoogleRoutes,
    /// Computed offline with Haversine great-circle distance and a mode road factor.
    HaversineEstimate,
}

/// Response of `computeTripRoute`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripComputeRouteResponse {
    /// Whether Google Routes API or the offline Haversine fallback answered.
    pub source: TripRouteSource,
    /// Estimated travel time in minutes.
    pub transit_minutes: i32,
    /// Estimated travel distance in kilometers (rounded to 1 decimal place).
    pub distance_km: f64,
    /// Optional encoded road polyline returned by Google Routes API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_polyline: Option<String>,
}

/// Validates a coordinate pair belonging to `field`.
pub(crate) fn validate_lat_lng(refused: &mut Refusals, field: &'static str, lat: f64, lng: f64) {
    if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
        refused.refuse(
            field,
            RefusalReason::Invalid,
            "latitude must be a finite number between -90 and 90",
        );
    }
    if !lng.is_finite() || !(-180.0..=180.0).contains(&lng) {
        refused.refuse(
            field,
            RefusalReason::Invalid,
            "longitude must be a finite number between -180 and 180",
        );
    }
}

/// Validates an optional `(lat, lng)` pair: either both absent or both valid WGS84 coordinates.
pub(crate) fn validate_optional_lat_lng(
    refused: &mut Refusals,
    lat_field: &'static str,
    lng_field: &'static str,
    lat: Option<f64>,
    lng: Option<f64>,
) {
    match (lat, lng) {
        (None, None) => {}
        (Some(_), None) => {
            refused.refuse(
                lng_field,
                RefusalReason::Required,
                format!("{lng_field} is required when {lat_field} is provided"),
            );
        }
        (None, Some(_)) => {
            refused.refuse(
                lat_field,
                RefusalReason::Required,
                format!("{lat_field} is required when {lng_field} is provided"),
            );
        }
        (Some(lat), Some(lng)) => {
            if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
                refused.refuse(
                    lat_field,
                    RefusalReason::Invalid,
                    "latitude must be between -90 and 90",
                );
            }
            if !lng.is_finite() || !(-180.0..=180.0).contains(&lng) {
                refused.refuse(
                    lng_field,
                    RefusalReason::Invalid,
                    "longitude must be between -180 and 180",
                );
            }
        }
    }
}
