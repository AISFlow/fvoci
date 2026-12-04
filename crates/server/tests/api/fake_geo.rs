//! Mock Google Maps Platform HTTP server for integration tests:
//! - Places API (New) Text Search (`POST /v1/places:searchText`)
//! - Routes API (`POST /directions/v2:computeRoutes`)
//! - Maps Static API (`GET /maps/api/staticmap`)
//!
//! Records every request (method, path, API key) so tests can assert exact key selection
//! (BYOK vs operator), rate limits, and zero outbound requests on offline or public-link calls.
#![expect(dead_code, reason = "each test uses a subset of controls")]

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State as Shared;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use fvoci_server::config::geo::GeoSettings;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// Synthetic operator API key used in tests.
pub(crate) const OPERATOR_GEO_KEY: &str = "AIzaSyOperatorKey0123456789abcdef";

/// Minimal valid 1x1 transparent PNG payload (67 bytes).
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

/// Recorded outbound request received by [`FakeGeo`].
#[derive(Debug, Clone)]
pub(crate) struct RecordedGeoRequest {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) api_key: Option<String>,
    pub(crate) body: Value,
}

#[derive(Default)]
struct State {
    recorded: Mutex<Vec<RecordedGeoRequest>>,
    status_override: Mutex<Option<u16>>,
}

/// Local loopback mock Google Maps Platform server.
pub(crate) struct FakeGeo {
    pub(crate) url: String,
    state: Arc<State>,
    serving: JoinHandle<()>,
}

impl FakeGeo {
    pub(crate) async fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind fake geo port");
        let addr = listener.local_addr().expect("fake geo local addr");
        let state = Arc::new(State::default());
        let router = Router::new()
            .fallback(handle)
            .with_state(Arc::clone(&state));
        let serving = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Self {
            url: format!("http://{addr}"),
            state,
            serving,
        }
    }

    /// `GeoSettings` pointing at this mock server with the synthetic operator key set.
    pub(crate) fn settings(&self) -> GeoSettings {
        GeoSettings {
            google_maps_api_key: OPERATOR_GEO_KEY.to_owned(),
            ..self.settings_without_operator_key()
        }
    }

    /// `GeoSettings` pointing at this mock server with NO operator key configured.
    pub(crate) fn settings_without_operator_key(&self) -> GeoSettings {
        GeoSettings {
            google_places_api_url: self.url.clone(),
            google_routes_api_url: self.url.clone(),
            google_static_maps_api_url: self.url.clone(),
            ..GeoSettings::default()
        }
    }

    /// Returns all recorded requests in arrival order.
    pub(crate) fn requests(&self) -> Vec<RecordedGeoRequest> {
        self.state.recorded.lock().expect("recorded lock").clone()
    }

    /// Clears recorded requests.
    pub(crate) fn clear(&self) {
        self.state.recorded.lock().expect("recorded lock").clear();
    }

    /// Forces upstream responses to return `status` (e.g. `500` or `403`).
    pub(crate) fn set_status(&self, status: Option<u16>) {
        *self.state.status_override.lock().expect("status lock") = status;
    }
}

impl Drop for FakeGeo {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

async fn handle(
    Shared(state): Shared<Arc<State>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let header_key = headers
        .get("x-goog-api-key")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let query_key = uri.query().and_then(|q| {
        q.split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(k, _)| *k == "key")
            .map(|(_, v)| v.to_owned())
    });
    let api_key = header_key.or(query_key);
    let parsed_body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    state
        .recorded
        .lock()
        .expect("recorded lock")
        .push(RecordedGeoRequest {
            method: method.as_str().to_owned(),
            path: uri.path().to_owned(),
            api_key,
            body: parsed_body,
        });

    if let Some(code) = *state.status_override.lock().expect("status lock") {
        let status = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        return (status, "mock error").into_response();
    }

    match uri.path() {
        "/v1/places:searchText" => {
            let payload = json!({
                "places": [{
                    "id": "ChIJ_synthetic_place_1",
                    "displayName": { "text": "Mather Point Overlook" },
                    "formattedAddress": "Grand Canyon Village, AZ 86023, USA",
                    "location": { "latitude": 36.0617, "longitude": -112.1079 },
                    "addressComponents": [
                        { "shortText": "US", "types": ["country", "political"] }
                    ],
                    "timeZone": { "id": "America/Phoenix" },
                    "regularOpeningHours": {
                        "weekdayDescriptions": ["Monday: Open 24 hours"]
                    }
                }]
            });
            (StatusCode::OK, axum::Json(payload)).into_response()
        }
        "/directions/v2:computeRoutes" => {
            let payload = json!({
                "routes": [{
                    "duration": "5400s",
                    "distanceMeters": 128_400,
                    "polyline": {
                        "encodedPolyline": "_p~iF~ps|U_ulLnnqC_mqNvxq@"
                    }
                }]
            });
            (StatusCode::OK, axum::Json(payload)).into_response()
        }
        "/maps/api/staticmap" => (
            StatusCode::OK,
            [("content-type", "image/png")],
            TINY_PNG.to_vec(),
        )
            .into_response(),
        _ => (StatusCode::NOT_FOUND, "unknown mock geo path").into_response(),
    }
}
