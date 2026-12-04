//! Server-proxied Google Maps Platform endpoints and offline geographic/calendar exports
//! for `ContainerKind::Trip`:
//! - `POST .../geo/parse-location` (100% offline URL/coordinate/DMS parser)
//! - `POST .../geo/places-search` (Places API New Text Search proxy)
//! - `POST .../geo/compute-route` (Routes API proxy with automatic Haversine fallback)
//! - `GET  .../geo/static-map` (Maps Static API same-origin PNG proxy, `Cache-Control: private, max-age=3600`)
//! - `GET  .../export.gpx`, `export.geojson`, `export.ics` (100% offline)

use axum::body::Bytes;
use axum::extract::Path;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderValue, StatusCode};
use axum::response::IntoResponse;
use fvoci_model::{
    TripComputeRouteRequest, TripComputeRouteResponse, TripLocationParseRequest,
    TripParsedLocation, TripPlacesSearchRequest, TripPlacesSearchResponse,
};
use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::contract::bodies::Binary;
use super::contract::params::{
    MemberWorkspaceId, TripId, TripStaticMapDay, TripStaticMapHeight, TripStaticMapWidth,
};
use super::contract::tag;
use super::query::{QueryParams, int_param, non_empty_opt};
use super::workspace::InTrip;
use super::{ApiResult, decode_object, json_response};
use crate::app::App;
use crate::error::AppError;

const DEFAULT_MAP_WIDTH: i64 = 640;
const DEFAULT_MAP_HEIGHT: i64 = 360;

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct StaticMapQuery {
    day: String,
    width: String,
    height: String,
}

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(handle_parse_trip_location))
        .routes(routes!(handle_search_trip_places))
        .routes(routes!(handle_compute_trip_route))
        .routes(routes!(handle_get_trip_static_map))
        .routes(routes!(handle_export_trip_gpx))
        .routes(routes!(handle_export_trip_geojson))
        .routes(routes!(handle_export_trip_ics))
}

/// Parse coordinates from a map URL or coordinate string (offline)
///
/// Extracts `(lat, lng)` and an optional label from Google Maps URLs, Apple Maps URLs,
/// decimal coordinates, or degrees-minutes-seconds (DMS) text without making any outbound
/// network calls. Returns 400 when no valid coordinates are found.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/geo/parse-location",
    operation_id = "parseTripLocation",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = TripLocationParseRequest,
    responses((status = 200, description = "Extracted coordinates and source syntax.", body = TripParsedLocation)),
)]
async fn handle_parse_trip_location(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let req: TripLocationParseRequest = decode_object(&body)?;
    let parsed = ws
        .app
        .trip_parse_location(&trip_id, &ws.caller.user_id, &req)
        .await?;
    Ok(json_response(&parsed))
}

/// Search places via server-proxied Google Places API (New)
///
/// Proxies Google Places Text Search through the server so the browser never calls Google
/// directly or weakens CSP. Refuses with 403 `external_geo_disabled` when the trip or
/// organization has external geo turned off (default in personal spaces), 503
/// `geo_not_configured` when no API key is set, 503 `geo_key_unreadable` when a sealed
/// organization key cannot be opened, 429 `geo_rate_limited` when operator-key hourly
/// quotas are exceeded, and 503 `geo_unavailable` if Google does not answer.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/geo/places-search",
    operation_id = "searchTripPlaces",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = TripPlacesSearchRequest,
    responses((status = 200, description = "Matching place candidates.", body = TripPlacesSearchResponse)),
)]
async fn handle_search_trip_places(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let req: TripPlacesSearchRequest = decode_object(&body)?;
    let res = ws
        .app
        .trip_places_search(&trip_id, &ws.caller.user_id, &req)
        .await?;
    Ok(json_response(&res))
}

/// Compute leg travel time, distance, and polyline
///
/// Calls Google Routes API via the server proxy when external geo is enabled and a key is
/// configured (`source: "google_routes"`), and automatically degrades to a pure-Rust
/// offline Haversine + road-factor estimate (`source: "haversine_estimate"`) when external
/// geo is disabled or unconfigured. May return 429 `geo_rate_limited`, 503
/// `geo_key_unreadable`, or 503 `geo_unavailable`.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/geo/compute-route",
    operation_id = "computeTripRoute",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = TripComputeRouteRequest,
    responses((status = 200, description = "Computed or estimated travel leg.", body = TripComputeRouteResponse)),
)]
async fn handle_compute_trip_route(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let req: TripComputeRouteRequest = decode_object(&body)?;
    let res = ws
        .app
        .trip_compute_route(&trip_id, &ws.caller.user_id, &req)
        .await?;
    Ok(json_response(&res))
}

/// Proxied same-origin static map PNG for a trip or day
///
/// Renders numbered stop markers and stored route polylines through Google Maps Static API
/// (clamped to `64..=640` pixels) and streams the verified `image/png` from the same origin
/// with `Cache-Control: private, max-age=3600`. Refuses with 403 `external_geo_disabled`
/// when external geo is off, 400 when no geocoded stops exist, 429 `geo_rate_limited`, or
/// 503 (`geo_not_configured`, `geo_key_unreadable`, `geo_unavailable`).
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/geo/static-map",
    operation_id = "getTripStaticMap",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripStaticMapDay, TripStaticMapWidth, TripStaticMapHeight),
    responses((status = 200, description = "Static map PNG image.", body = inline(Binary), content_type = "image/png")),
)]
async fn handle_get_trip_static_map(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    QueryParams(query): QueryParams<StaticMapQuery>,
) -> ApiResult {
    let width_i64 = int_param(&query.width, "width", DEFAULT_MAP_WIDTH)?;
    let height_i64 = int_param(&query.height, "height", DEFAULT_MAP_HEIGHT)?;
    if !(64..=640).contains(&width_i64) {
        return Err(
            AppError::bad_request("width must be between 64 and 640").with_parameter("width")
        );
    }
    if !(64..=640).contains(&height_i64) {
        return Err(
            AppError::bad_request("height must be between 64 and 640").with_parameter("height")
        );
    }
    let width = u16::try_from(width_i64).unwrap_or(640);
    let height = u16::try_from(height_i64).unwrap_or(360);
    let day = non_empty_opt(&query.day);
    let png = ws
        .app
        .trip_static_map(&trip_id, &ws.caller.user_id, day.as_deref(), width, height)
        .await?;
    let response = (
        StatusCode::OK,
        [
            (CONTENT_TYPE, HeaderValue::from_static("image/png")),
            (
                CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=3600"),
            ),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        ],
        png,
    )
        .into_response();
    Ok(response)
}

/// Export trip waypoints and routes as GPX 1.1 (offline)
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/export.gpx",
    operation_id = "exportTripGpx",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "GPX 1.1 document.", body = String, content_type = "application/gpx+xml")),
)]
async fn handle_export_trip_gpx(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let (filename, xml) = ws.app.export_trip_gpx(&trip_id, &ws.caller.user_id).await?;
    Ok(attachment_response(
        "application/gpx+xml; charset=utf-8",
        &filename,
        xml,
    ))
}

/// Export trip stops, bookings, and route lines as `GeoJSON` (offline)
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/export.geojson",
    operation_id = "exportTripGeoJson",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "RFC 7946 GeoJSON FeatureCollection.", body = String, content_type = "application/geo+json")),
)]
async fn handle_export_trip_geojson(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let (filename, body) = ws
        .app
        .export_trip_geojson(&trip_id, &ws.caller.user_id)
        .await?;
    Ok(attachment_response(
        "application/geo+json; charset=utf-8",
        &filename,
        body,
    ))
}

/// Export trip itinerary stops and bookings as RFC 5545 iCalendar `.ics` (offline)
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/export.ics",
    operation_id = "exportTripIcs",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "RFC 5545 iCalendar document.", body = String, content_type = "text/calendar; charset=utf-8")),
)]
async fn handle_export_trip_ics(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let (filename, ics) = ws.app.export_trip_ics(&trip_id, &ws.caller.user_id).await?;
    Ok(attachment_response(
        "text/calendar; charset=utf-8",
        &filename,
        ics,
    ))
}

fn attachment_response(
    content_type: &'static str,
    filename: &str,
    body: String,
) -> axum::response::Response {
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"));
    (
        StatusCode::OK,
        [
            (CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (CONTENT_DISPOSITION, disposition),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        ],
        body,
    )
        .into_response()
}
