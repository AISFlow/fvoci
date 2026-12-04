//! Google Maps Platform proxy configuration (`google_maps_*`, `google_*_api_url`, `geo_*`):
//! optional operator API key (`FVOCI_GOOGLE_MAPS_API_KEY`), SSRF-locked Google endpoints
//! (with loopback `http://` override for mock test servers), 8-second request timeout, and
//! hourly rate limits when using the operator key. Secrets never appear in diagnostics.

use std::fmt;
use std::time::Duration;

use anyhow::{anyhow, bail};
use serde::Deserialize;
use serde_json::{Map, Value};

use super::mail::loopback_address;

pub(super) const ENV_KEYS: [(&str, super::EnvKind); 6] = [
    ("google_maps_api_key", super::EnvKind::Text),
    ("google_places_api_url", super::EnvKind::Text),
    ("google_routes_api_url", super::EnvKind::Text),
    ("google_static_maps_api_url", super::EnvKind::Text),
    ("geo_requests_per_user_hour", super::EnvKind::Number),
    ("geo_requests_per_org_hour", super::EnvKind::Number),
];

const SECRET_KEYS: [&str; 1] = ["google_maps_api_key"];

/// Default Google Places API (New) base URL.
pub const DEFAULT_GOOGLE_PLACES_API_URL: &str = "https://places.googleapis.com";
/// Default Google Routes API base URL.
pub const DEFAULT_GOOGLE_ROUTES_API_URL: &str = "https://routes.googleapis.com";
/// Default Google Maps Static API base URL.
pub const DEFAULT_GOOGLE_STATIC_MAPS_API_URL: &str = "https://maps.googleapis.com";

/// Per-request total timeout for all Google Maps Platform proxy calls (8 seconds).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// TCP/TLS connect timeout for Google Maps Platform proxy calls.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);

/// Google Maps Platform configuration keys flattened into the main `Configuration`.
#[derive(Clone, Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(default)]
pub struct GeoSettings {
    /// Operator Google Maps Platform API key used when an org has no BYOK key; empty for none.
    pub google_maps_api_key: String,
    /// Scheme, host, and optional port for Google Places API (New).
    pub google_places_api_url: String,
    /// Scheme, host, and optional port for Google Routes API.
    pub google_routes_api_url: String,
    /// Scheme, host, and optional port for Google Maps Static API.
    pub google_static_maps_api_url: String,
    /// Hourly request cap per user when consuming the operator key (`0` = unlimited).
    pub geo_requests_per_user_hour: u32,
    /// Hourly request cap per organization when consuming the operator key (`0` = unlimited).
    pub geo_requests_per_org_hour: u32,
    /// Per-request timeout (not a config file key; tests may shorten it).
    #[serde(skip)]
    pub timeout: Duration,
}

impl Default for GeoSettings {
    fn default() -> Self {
        Self {
            google_maps_api_key: String::new(),
            google_places_api_url: DEFAULT_GOOGLE_PLACES_API_URL.to_owned(),
            google_routes_api_url: DEFAULT_GOOGLE_ROUTES_API_URL.to_owned(),
            google_static_maps_api_url: DEFAULT_GOOGLE_STATIC_MAPS_API_URL.to_owned(),
            geo_requests_per_user_hour: 60,
            geo_requests_per_org_hour: 300,
            timeout: REQUEST_TIMEOUT,
        }
    }
}

impl fmt::Debug for GeoSettings {
    /// Never prints the operator API key or URL credentials.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeoSettings")
            .field(
                "has_google_maps_api_key",
                &!self.google_maps_api_key.is_empty(),
            )
            .field(
                "google_places_api_url",
                &shown_url(&self.google_places_api_url),
            )
            .field(
                "google_routes_api_url",
                &shown_url(&self.google_routes_api_url),
            )
            .field(
                "google_static_maps_api_url",
                &shown_url(&self.google_static_maps_api_url),
            )
            .field(
                "geo_requests_per_user_hour",
                &self.geo_requests_per_user_hour,
            )
            .field("geo_requests_per_org_hour", &self.geo_requests_per_org_hour)
            .finish_non_exhaustive()
    }
}

/// A validated Google Maps Platform API key whose plaintext is exposed only when building
/// outbound requests.
#[derive(Clone, PartialEq, Eq)]
pub struct GeoApiKey(String);

impl GeoApiKey {
    /// Constructs a validated key if printable ASCII without spaces within length bounds.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        fvoci_model::is_geo_api_key(text).then(|| Self(text.to_owned()))
    }

    /// Exposes the raw key string solely for outbound Google Maps requests.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for GeoApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GeoApiKey(..)")
    }
}

/// Checked Google Maps Platform service configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeoService {
    /// Validated `scheme://host[:port]` for Google Places API (New).
    pub places_url: String,
    /// Validated `scheme://host[:port]` for Google Routes API.
    pub routes_url: String,
    /// Validated `scheme://host[:port]` for Google Maps Static API.
    pub static_maps_url: String,
    /// Optional operator Google Maps API key.
    pub operator_key: Option<GeoApiKey>,
    /// Per-user hourly limit when using the operator key (`None` = unlimited).
    pub per_user_hour: Option<u32>,
    /// Per-organization hourly limit when using the operator key (`None` = unlimited).
    pub per_org_hour: Option<u32>,
    /// Per-request total timeout (default 8s).
    pub timeout: Duration,
    /// TCP/TLS connect timeout.
    pub connect_timeout: Duration,
}

impl GeoSettings {
    /// Validates and builds [`GeoService`].
    ///
    /// # Errors
    ///
    /// Returns an error naming the offending configuration key (never secret values) when
    /// the key format or any base URL is invalid.
    pub fn service(&self) -> anyhow::Result<GeoService> {
        let key = self.google_maps_api_key.trim();
        let operator_key = if key.is_empty() {
            None
        } else {
            Some(GeoApiKey::new(key).ok_or_else(|| {
                anyhow!("google_maps_api_key has a character it cannot have, or is too long")
            })?)
        };
        Ok(GeoService {
            places_url: check_endpoint("google_places_api_url", &self.google_places_api_url)?,
            routes_url: check_endpoint("google_routes_api_url", &self.google_routes_api_url)?,
            static_maps_url: check_endpoint(
                "google_static_maps_api_url",
                &self.google_static_maps_api_url,
            )?,
            operator_key,
            per_user_hour: (self.geo_requests_per_user_hour > 0)
                .then_some(self.geo_requests_per_user_hour),
            per_org_hour: (self.geo_requests_per_org_hour > 0)
                .then_some(self.geo_requests_per_org_hour),
            timeout: self.timeout,
            connect_timeout: CONNECT_TIMEOUT.min(self.timeout),
        })
    }
}

fn check_endpoint(key: &'static str, raw: &str) -> anyhow::Result<String> {
    let refused = || {
        anyhow!(
            "{key} must be https://host[:port] (http only to a loopback address such as \
             127.0.0.1), without a path, query, or credentials"
        )
    };
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| refused())?;
    let plain_loopback = url.scheme() == "http" && loopback_address(&url).is_some();
    if !(url.scheme() == "https" || plain_loopback)
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none()
    {
        return Err(refused());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn shown_url(url: &str) -> &str {
    match reqwest::Url::parse(url) {
        Ok(parsed) if !parsed.username().is_empty() || parsed.password().is_some() => "<hidden>",
        _ if url.contains('@') => "<hidden>",
        _ => url,
    }
}

/// Ensures secret keys in raw JSON config are strings before deserializing.
pub(super) fn check_secrets_are_text(keys: &Map<String, Value>) -> anyhow::Result<()> {
    for key in SECRET_KEYS {
        match keys.get(key) {
            None | Some(Value::String(_)) => {}
            Some(_) => bail!("{key} must be a string"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_key_redaction_hold() {
        let svc = GeoSettings::default().service().expect("defaults valid");
        assert_eq!(svc.places_url, DEFAULT_GOOGLE_PLACES_API_URL);
        assert_eq!(svc.routes_url, DEFAULT_GOOGLE_ROUTES_API_URL);
        assert_eq!(svc.static_maps_url, DEFAULT_GOOGLE_STATIC_MAPS_API_URL);
        assert_eq!(svc.operator_key, None);
        assert_eq!(svc.timeout, Duration::from_secs(8));

        let with_key = GeoSettings {
            google_maps_api_key: "AIzaSySyntheticTestKey12345".to_owned(),
            ..GeoSettings::default()
        };
        let rendered = format!("{with_key:?} {:?}", with_key.service().expect("valid"));
        assert!(
            !rendered.contains("AIzaSySyntheticTestKey12345"),
            "key must never appear in Debug: {rendered}"
        );
    }

    #[test]
    fn non_https_non_loopback_urls_are_refused() {
        let bad = GeoSettings {
            google_places_api_url: "http://evil.example".to_owned(),
            ..GeoSettings::default()
        };
        assert!(bad.service().is_err(), "non-loopback http must be refused");
        let loopback = GeoSettings {
            google_places_api_url: "http://127.0.0.1:19999".to_owned(),
            ..GeoSettings::default()
        };
        assert_eq!(
            loopback.service().expect("loopback ok").places_url,
            "http://127.0.0.1:19999"
        );
    }
}
