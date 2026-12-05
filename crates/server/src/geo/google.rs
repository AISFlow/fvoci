//! Outbound HTTP client for Google Maps Platform:
//! - Places API (New) Text Search (`POST /v1/places:searchText`)
//! - Routes API (`POST /directions/v2:computeRoutes`)
//! - Maps Static API (`GET /maps/api/staticmap`)
//!
//! No redirect is followed and no environment proxy is used. Responses are streamed up to a
//! fixed byte ceiling. API keys are never included in errors or logs.

use std::fmt::Write as _;

use fvoci_model::{
    GeoPoint, TripComputeRouteRequest, TripComputeRouteResponse, TripPlaceCandidate,
    TripPlacesSearchRequest, TripRouteSource, TripTransitMode, estimate_route_haversine,
};
use serde::Deserialize;
use serde_json::json;

use crate::config::geo::{GeoApiKey, GeoService};

/// Maximum JSON response bytes read from Google Places / Routes APIs (1 MiB).
const MAX_JSON_BYTES: usize = 1024 * 1024;
/// Maximum PNG response bytes read from Google Maps Static API (2 MiB).
const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;
/// Maximum width or height of a proxied static map image.
pub(crate) const MAX_STATIC_MAP_DIM: u16 = 640;
/// PNG magic header bytes.
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Failure modes returned by [`GoogleMaps`] calls (never containing secrets or raw URLs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GeoFailure {
    /// Upstream refused the API key (`401`/`403`).
    KeyRejected,
    /// Upstream rate-limited the request (`429`).
    RateLimited,
    /// Upstream timed out, could not be reached, or returned `5xx`.
    Unreachable,
    /// Upstream returned an unexpected status, oversized body, or malformed payload.
    Broken(&'static str),
}

impl GeoFailure {
    /// Short machine-readable tag for logs and diagnostics.
    pub(crate) const fn kind(&self) -> &'static str {
        match self {
            Self::KeyRejected => "key_rejected",
            Self::RateLimited => "rate_limited",
            Self::Unreachable => "unreachable",
            Self::Broken(tag) => tag,
        }
    }
}

/// Parameters for proxying a Google Maps Static API image.
#[derive(Debug, Clone)]
pub(crate) struct StaticMapSpec {
    /// Image width in pixels (`1..=640`).
    pub width: u16,
    /// Image height in pixels (`1..=640`).
    pub height: u16,
    /// Ordered day-stop coordinates to render as numbered markers.
    pub markers: Vec<GeoPoint>,
    /// Optional encoded Google polyline paths to draw.
    pub polylines: Vec<String>,
}

/// HTTP client talking to Google Maps Platform endpoints (or loopback mock servers in tests).
#[derive(Debug)]
pub(crate) struct GoogleMaps {
    client: reqwest::Client,
    places_url: String,
    routes_url: String,
    static_maps_url: String,
}

impl GoogleMaps {
    /// Creates a hardened `reqwest::Client` without redirects or env proxies.
    ///
    /// # Errors
    ///
    /// Returns an error if `reqwest::ClientBuilder::build` fails.
    pub(crate) fn new(service: &GeoService) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(service.connect_timeout)
            .timeout(service.timeout)
            .build()?;
        Ok(Self {
            client,
            places_url: service.places_url.clone(),
            routes_url: service.routes_url.clone(),
            static_maps_url: service.static_maps_url.clone(),
        })
    }

    /// Proxies Google Places API (New) Text Search.
    pub(crate) async fn places_search(
        &self,
        key: &GeoApiKey,
        req: &TripPlacesSearchRequest,
    ) -> Result<Vec<TripPlaceCandidate>, GeoFailure> {
        let endpoint = format!("{}/v1/places:searchText", self.places_url);
        let mut body = json!({
            "textQuery": req.query.trim(),
            "pageSize": fvoci_model::GEO_MAX_PLACES_RESULTS,
        });
        if let Some(map) = body.as_object_mut() {
            if let Some(lang) = req
                .language_code
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                map.insert("languageCode".to_owned(), json!(lang.trim()));
            }
            if let Some(region) = req.region_code.as_deref().filter(|s| !s.trim().is_empty()) {
                map.insert("regionCode".to_owned(), json!(region.trim()));
            }
            if let (Some(lat), Some(lng)) = (req.bias_lat, req.bias_lng) {
                map.insert(
                    "locationBias".to_owned(),
                    json!({
                        "circle": {
                            "center": { "latitude": lat, "longitude": lng },
                            "radius": 50_000.0
                        }
                    }),
                );
            }
        }
        let response = self
            .client
            .post(endpoint)
            .header("X-Goog-Api-Key", key.expose())
            .header(
                "X-Goog-FieldMask",
                "places.id,places.displayName,places.formattedAddress,places.location,\
                 places.addressComponents,places.timeZone,places.regularOpeningHours",
            )
            .json(&body)
            .send()
            .await
            .map_err(|_| GeoFailure::Unreachable)?;
        let bytes = read_bounded(response, MAX_JSON_BYTES).await?;
        let parsed: PlacesResponse =
            serde_json::from_slice(&bytes).map_err(|_| GeoFailure::Broken("invalid_json"))?;
        Ok(parsed
            .places
            .into_iter()
            .filter_map(convert_place)
            .collect())
    }

    /// Proxies Google Routes API `computeRoutes` for a leg on the ground. A flight, a
    /// ferry or a leg of no mode has no road for Google to route: it is estimated
    /// offline ([`estimate_route_haversine`]) and Google is not asked.
    pub(crate) async fn compute_route(
        &self,
        key: &GeoApiKey,
        req: &TripComputeRouteRequest,
    ) -> Result<TripComputeRouteResponse, GeoFailure> {
        let Some(travel_mode) = routes_travel_mode(req.transit_mode) else {
            return Ok(estimate_route_haversine(
                req.origin,
                req.destination,
                req.transit_mode,
            ));
        };
        let endpoint = format!("{}/directions/v2:computeRoutes", self.routes_url);
        let body = json!({
            "origin": {
                "location": {
                    "latLng": { "latitude": req.origin.lat, "longitude": req.origin.lng }
                }
            },
            "destination": {
                "location": {
                    "latLng": { "latitude": req.destination.lat, "longitude": req.destination.lng }
                }
            },
            "travelMode": travel_mode,
            "units": "METRIC"
        });
        let response = self
            .client
            .post(endpoint)
            .header("X-Goog-Api-Key", key.expose())
            .header(
                "X-Goog-FieldMask",
                "routes.duration,routes.distanceMeters,routes.polyline.encodedPolyline",
            )
            .json(&body)
            .send()
            .await
            .map_err(|_| GeoFailure::Unreachable)?;
        let bytes = read_bounded(response, MAX_JSON_BYTES).await?;
        let parsed: RoutesResponse =
            serde_json::from_slice(&bytes).map_err(|_| GeoFailure::Broken("invalid_json"))?;
        let route = parsed
            .routes
            .into_iter()
            .next()
            .ok_or(GeoFailure::Broken("no_routes"))?;
        let transit_minutes = parse_google_duration_minutes(route.duration.as_deref())
            .ok_or(GeoFailure::Broken("invalid_duration"))?;
        let meters = route.distance_meters.unwrap_or(0).max(0);
        let distance_km =
            ((f64::from(u32::try_from(meters).unwrap_or(u32::MAX)) / 100.0).round()) / 10.0;
        let route_polyline = route
            .polyline
            .and_then(|p| p.encoded_polyline)
            .filter(|s| !s.is_empty());
        Ok(TripComputeRouteResponse {
            source: TripRouteSource::GoogleRoutes,
            transit_minutes,
            distance_km,
            route_polyline,
        })
    }

    /// Proxies Google Maps Static API, validating PNG header and byte cap.
    pub(crate) async fn static_map(
        &self,
        key: &GeoApiKey,
        spec: &StaticMapSpec,
    ) -> Result<Vec<u8>, GeoFailure> {
        let width = spec.width.clamp(64, MAX_STATIC_MAP_DIM);
        let height = spec.height.clamp(64, MAX_STATIC_MAP_DIM);
        let mut url = format!(
            "{}/maps/api/staticmap?size={width}x{height}&scale=2&format=png&key={}",
            self.static_maps_url,
            percent_encode_query(key.expose())
        );
        for (idx, pt) in spec.markers.iter().take(25).enumerate() {
            let label =
                char::from_digit(u32::try_from((idx % 9) + 1).unwrap_or(1), 10).unwrap_or('1');
            let mut val = String::new();
            let _ = write!(val, "label:{label}|{:.6},{:.6}", pt.lat, pt.lng);
            let _ = write!(url, "&markers={}", percent_encode_query(&val));
        }
        for poly in spec.polylines.iter().take(8) {
            if !poly.is_empty() && poly.len() <= 4096 {
                let path = format!("weight:4|enc:{poly}");
                let _ = write!(url, "&path={}", percent_encode_query(&path));
            }
        }
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|_| GeoFailure::Unreachable)?;
        let bytes = read_bounded(response, MAX_IMAGE_BYTES).await?;
        if bytes.len() < PNG_SIGNATURE.len() || &bytes[..8] != PNG_SIGNATURE {
            return Err(GeoFailure::Broken("not_png"));
        }
        Ok(bytes)
    }
}

fn percent_encode_query(input: &str) -> String {
    percent_encoding::utf8_percent_encode(input, UNRESERVED).to_string()
}

/// What a query of RFC 3986 takes as it is: letters, digits and `-`, `_`, `.`, `~`.
const UNRESERVED: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

async fn read_bounded(
    mut response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, GeoFailure> {
    let status = response.status().as_u16();
    if status != 200 {
        return Err(match status {
            401 | 403 => GeoFailure::KeyRejected,
            429 => GeoFailure::RateLimited,
            500..=599 => GeoFailure::Unreachable,
            _ => GeoFailure::Broken("upstream_status"),
        });
    }
    if let Some(len) = response.content_length()
        && usize::try_from(len).is_ok_and(|n| n > max_bytes)
    {
        return Err(GeoFailure::Broken("body_too_large"));
    }
    let mut out = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| GeoFailure::Unreachable)?
    {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(GeoFailure::Broken("body_too_large"));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn parse_google_duration_minutes(raw: Option<&str>) -> Option<i32> {
    let s = raw?.trim().strip_suffix('s')?;
    let secs: f64 = s.parse().ok()?;
    if !secs.is_finite() || secs < 0.0 {
        return None;
    }
    let mins = (secs / 60.0).round();
    if mins > f64::from(i32::MAX) {
        return None;
    }
    let rounded: i32 = format!("{mins:.0}").parse().ok()?;
    Some(rounded)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlacesResponse {
    #[serde(default)]
    places: Vec<GooglePlace>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GooglePlace {
    id: Option<String>,
    display_name: Option<LocalizedText>,
    formatted_address: Option<String>,
    location: Option<GoogleLatLng>,
    #[serde(default)]
    address_components: Vec<AddressComponent>,
    time_zone: Option<GoogleTimeZone>,
    regular_opening_hours: Option<OpeningHours>,
}

#[derive(Deserialize)]
struct LocalizedText {
    text: Option<String>,
}

#[derive(Deserialize)]
struct GoogleLatLng {
    latitude: f64,
    longitude: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddressComponent {
    short_text: Option<String>,
    #[serde(default)]
    types: Vec<String>,
}

#[derive(Deserialize)]
struct GoogleTimeZone {
    id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpeningHours {
    #[serde(default)]
    weekday_descriptions: Vec<String>,
}

fn convert_place(place: GooglePlace) -> Option<TripPlaceCandidate> {
    let loc = place.location?;
    if !loc.latitude.is_finite()
        || !loc.longitude.is_finite()
        || !(-90.0..=90.0).contains(&loc.latitude)
        || !(-180.0..=180.0).contains(&loc.longitude)
    {
        return None;
    }
    let title = place
        .display_name
        .and_then(|d| d.text)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| place.formatted_address.clone())?;
    let country_code = place
        .address_components
        .into_iter()
        .find(|c| c.types.iter().any(|t| t == "country"))
        .and_then(|c| c.short_text)
        .filter(|s| !s.trim().is_empty());
    let open_hours = place
        .regular_opening_hours
        .map(|h| h.weekday_descriptions.join("; "))
        .filter(|s| !s.is_empty());
    Some(TripPlaceCandidate {
        title,
        formatted_address: place.formatted_address.unwrap_or_default(),
        lat: loc.latitude,
        lng: loc.longitude,
        google_place_id: place.id.unwrap_or_default(),
        country_code,
        iana_tz: place.time_zone.and_then(|tz| tz.id),
        open_hours,
    })
}

#[derive(Deserialize)]
struct RoutesResponse {
    #[serde(default)]
    routes: Vec<GoogleRoute>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleRoute {
    duration: Option<String>,
    distance_meters: Option<i64>,
    polyline: Option<GooglePolyline>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GooglePolyline {
    encoded_polyline: Option<String>,
}

/// The Routes API `travelMode` of a leg Google routes on the ground; `None` for a flight,
/// a ferry and a leg of no mode, which Google is never asked to route.
pub(crate) const fn routes_travel_mode(mode: TripTransitMode) -> Option<&'static str> {
    match mode {
        TripTransitMode::Drive => Some("DRIVE"),
        TripTransitMode::Walk => Some("WALK"),
        TripTransitMode::Transit => Some("TRANSIT"),
        TripTransitMode::Flight | TripTransitMode::Ferry | TripTransitMode::None => None,
    }
}
