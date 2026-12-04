//! Organization-level Google Maps Platform BYOK settings (`org_geo_settings`) and
//! server-proxied geo operations for `ContainerKind::Trip`.
//!
//! Security & privacy invariants:
//! - Plaintext Google Maps API keys are never returned, audited, or logged.
//! - Organization BYOK keys are sealed with `FVOCI_SECRET_KEY` (AES-256-GCM) bound to
//!   `org_id` via [`geo_key_context`].
//! - External calls are blocked (`403 external_geo_disabled`) whenever a trip's
//!   `allow_external_geo` is `false` (default in `OrgKind::Personal`) or the organization
//!   explicitly disabled external geo.
//! - Operator-key usage enforces per-user and per-organization sliding-window hourly limits.
//! - `compute-route` degrades gracefully to offline Haversine + road-factor estimates when
//!   external geo is disabled or unconfigured.

use fvoci_model::{
    GeoKeySource, GeoPoint, OrgGeoSettingsChange, OrgGeoSettingsView, RefusalReason, Refusals,
    TripComputeRouteRequest, TripComputeRouteResponse, TripGeoStatus, TripLocationParseRequest,
    TripParsedLocation, TripPlacesSearchRequest, TripPlacesSearchResponse, TripSettings,
    estimate_route_haversine, geo_key_hint, is_calendar_date, parse_location_text,
};
use fvoci_store::{GeoApiKeyChange, OrgGeoChange, OrgGeoSettings};

use super::App;
use crate::config::geo::GeoApiKey;
use crate::error::{AppError, OrMissing as _, Reason};
use crate::geo::{GeoFailure, StaticMapSpec, routes_travel_mode};
use crate::permissions::ContainerPermission;

/// Denial text for callers who may not read a trip's geographic data.
const TRIP_GEO_READ_DENIED: &str = "access denied to trip";

/// AES-256-GCM sealing context binding an organization's Google Maps API key to `org_id`.
#[must_use]
pub fn geo_key_context(org_id: &str) -> Vec<u8> {
    let mut context = b"org geo api key".to_vec();
    let length = u64::try_from(org_id.len()).unwrap_or(u64::MAX);
    context.extend_from_slice(&length.to_be_bytes());
    context.extend_from_slice(org_id.as_bytes());
    context
}

/// Resolved Google Maps API key for an organization.
enum EffectiveGeoKey {
    /// Organization's own BYOK key, decrypted.
    Org(GeoApiKey),
    /// Server operator's fallback key (`FVOCI_GOOGLE_MAPS_API_KEY`).
    Operator(GeoApiKey),
    /// Neither org nor operator configured a key.
    None,
    /// Organization stored a sealed key, but it could not be decrypted with `FVOCI_SECRET_KEY`.
    Unreadable,
}

impl EffectiveGeoKey {
    const fn source(&self) -> GeoKeySource {
        match self {
            Self::Org(_) | Self::Unreadable => GeoKeySource::Org,
            Self::Operator(_) => GeoKeySource::Operator,
            Self::None => GeoKeySource::None,
        }
    }
}

fn external_geo_disabled() -> AppError {
    AppError::forbidden("external Google Maps proxy is disabled for this trip or organization")
        .with_reason(Reason::ExternalGeoDisabled)
}

fn geo_not_configured() -> AppError {
    AppError::service_unavailable("no Google Maps API key is configured")
        .with_reason(Reason::GeoNotConfigured)
}

fn geo_key_unreadable() -> AppError {
    AppError::service_unavailable(
        "the organization's Google Maps API key could not be decrypted; store it again",
    )
    .with_reason(Reason::GeoKeyUnreadable)
}

fn geo_failure(failure: &GeoFailure) -> AppError {
    tracing::warn!(failure = failure.kind(), "Google Maps proxy call failed");
    AppError::service_unavailable("Google Maps service is unavailable; try again later")
        .with_reason(Reason::GeoUnavailable)
}

impl App {
    /// Current handle's organization ID.
    fn geo_org_id(&self) -> Result<String, AppError> {
        self.store()
            .tenant()
            .org_id()
            .ok_or_else(|| AppError::internal("geo handle names no organization"))
    }

    /// Resolves which Google Maps API key applies to `org_id` given `stored`.
    fn effective_geo_key(&self, org_id: &str, stored: &OrgGeoSettings) -> EffectiveGeoKey {
        if let Some(sealed) = &stored.encrypted_api_key {
            let opened = self
                .config()
                .secret_key
                .as_ref()
                .and_then(|key| key.open(sealed, &geo_key_context(org_id)).ok())
                .and_then(|plain| GeoApiKey::new(&plain));
            return opened.map_or(EffectiveGeoKey::Unreadable, EffectiveGeoKey::Org);
        }
        self.inner
            .geo
            .service()
            .operator_key
            .clone()
            .map_or(EffectiveGeoKey::None, EffectiveGeoKey::Operator)
    }

    /// Returns whether the organization allows external geo calls given `stored`.
    ///
    /// When no explicit row has been saved (`updated_at == 0`), an operator key is usable
    /// unless a trip opts out via `trip_settings.allow_external_geo`. Once an admin saves
    /// `org_geo_settings`, `stored.enabled` governs explicitly.
    fn org_geo_enabled(&self, stored: &OrgGeoSettings) -> bool {
        if stored.updated_at > 0 {
            stored.enabled
        } else {
            self.inner.geo.service().operator_key.is_some()
        }
    }

    fn geo_view_of(&self, org_id: &str, stored: &OrgGeoSettings) -> OrgGeoSettingsView {
        let service = self.inner.geo.service();
        OrgGeoSettingsView {
            enabled: self.org_geo_enabled(stored),
            has_org_api_key: stored.encrypted_api_key.is_some(),
            key_hint: stored.key_hint.clone(),
            operator_key_available: service.operator_key.is_some(),
            effective_source: self.effective_geo_key(org_id, stored).source(),
            updated_at: stored.updated_at,
        }
    }

    /// Computes effective [`TripGeoStatus`] for a Trip snapshot without making external calls.
    ///
    /// # Errors
    ///
    /// Returns the store's error if organization geo settings cannot be read.
    pub(crate) async fn trip_geo_status(
        &self,
        settings: &TripSettings,
    ) -> Result<TripGeoStatus, AppError> {
        let org_id = self.geo_org_id()?;
        let stored = self.store().org_geo_settings().await?;
        let effective = self.effective_geo_key(&org_id, &stored);
        let org_enabled = self.org_geo_enabled(&stored);
        let key_usable = matches!(
            effective,
            EffectiveGeoKey::Org(_) | EffectiveGeoKey::Operator(_)
        );
        Ok(TripGeoStatus {
            external_geo_allowed: settings.allow_external_geo && org_enabled && key_usable,
            operator_key_available: self.inner.geo.service().operator_key.is_some(),
            effective_source: effective.source(),
        })
    }

    /// Reads organization Google Maps BYOK settings for an organization administrator.
    ///
    /// # Errors
    ///
    /// Returns the store's error.
    pub async fn org_geo_settings(&self, org_id: &str) -> Result<OrgGeoSettingsView, AppError> {
        let stored = self.store().org_geo_settings().await?;
        Ok(self.geo_view_of(org_id, &stored))
    }

    /// Stores organization Google Maps BYOK settings as administrator `actor_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid input, 409 (`secret_key_required`) if sealing an API key
    /// without `FVOCI_SECRET_KEY`, 404 if `actor_id` is not an org admin, or store errors.
    pub async fn put_org_geo_settings(
        &self,
        org_id: &str,
        actor_id: &str,
        change: &OrgGeoSettingsChange,
    ) -> Result<OrgGeoSettingsView, AppError> {
        change.validate()?;
        let api_key = match (&change.api_key, change.clear_api_key) {
            (Some(plain), _) => {
                let Some(secret_key) = &self.config().secret_key else {
                    return Err(AppError::conflict(
                        "the server has no secret_key to seal the Google Maps API key with",
                    )
                    .with_reason(Reason::SecretKeyRequired));
                };
                GeoApiKeyChange::Set {
                    sealed: secret_key.seal(plain, &geo_key_context(org_id)),
                    hint: geo_key_hint(plain),
                }
            }
            (None, true) => GeoApiKeyChange::Clear,
            (None, false) => GeoApiKeyChange::Keep,
        };
        let stored = self
            .store()
            .put_org_geo_settings(
                &OrgGeoChange {
                    enabled: change.enabled,
                    api_key,
                },
                actor_id,
            )
            .await
            .or_missing("organization")?;
        Ok(self.geo_view_of(org_id, &stored))
    }

    /// Deletes the organization's `org_geo_settings` row, clearing any stored BYOK key.
    ///
    /// # Errors
    ///
    /// Returns 404 if `actor_id` is not an org admin, or the store's error.
    pub async fn delete_org_geo_settings(
        &self,
        org_id: &str,
        actor_id: &str,
    ) -> Result<OrgGeoSettingsView, AppError> {
        let stored = self
            .store()
            .delete_org_geo_settings(actor_id)
            .await
            .or_missing("organization")?;
        Ok(self.geo_view_of(org_id, &stored))
    }

    /// Enforces hourly limits when consuming the operator key.
    fn take_operator_geo_turn(&self, user_id: &str, org_id: &str) -> Result<(), AppError> {
        self.inner
            .geo
            .limits()
            .take(user_id, org_id)
            .map_err(|wait| {
                AppError::quota_reached(
                    "too many Google Maps proxy requests in the hour",
                    Reason::GeoRateLimited,
                    wait,
                )
            })
    }

    /// Resolves an active API key for strict proxy endpoints (`places-search`, `static-map`),
    /// checking trip opt-in, org toggle, key decryptability, and operator-key rate limits.
    async fn require_active_geo_key(
        &self,
        user_id: &str,
        settings: &TripSettings,
    ) -> Result<GeoApiKey, AppError> {
        if !settings.allow_external_geo {
            return Err(external_geo_disabled());
        }
        let org_id = self.geo_org_id()?;
        let stored = self.store().org_geo_settings().await?;
        if stored.updated_at > 0 && !stored.enabled {
            return Err(external_geo_disabled());
        }
        match self.effective_geo_key(&org_id, &stored) {
            EffectiveGeoKey::Org(key) => Ok(key),
            EffectiveGeoKey::Operator(key) => {
                self.take_operator_geo_turn(user_id, &org_id)?;
                Ok(key)
            }
            EffectiveGeoKey::None => Err(geo_not_configured()),
            EffectiveGeoKey::Unreadable => Err(geo_key_unreadable()),
        }
    }

    /// Offline URL / decimal / DMS coordinate parser (`POST .../geo/parse-location`).
    /// Never makes outbound network calls.
    ///
    /// # Errors
    ///
    /// Returns 400 if `req` is invalid or contains no parseable coordinates, 403/404 if the
    /// caller cannot read the trip, or store errors.
    pub async fn trip_parse_location(
        &self,
        container_id: &str,
        user_id: &str,
        req: &TripLocationParseRequest,
    ) -> Result<TripParsedLocation, AppError> {
        req.validate()?;
        let on = self.reach(user_id, container_id).await?;
        on.require(ContainerPermission::View, TRIP_GEO_READ_DENIED)?;
        parse_location_text(&req.text).ok_or_else(|| {
            let mut refused = Refusals::new();
            refused.refuse(
                "text",
                RefusalReason::InvalidFormat,
                "could not extract coordinates from the provided URL or text",
            );
            AppError::from(refused)
        })
    }

    /// Proxies Google Places API (New) Text Search (`POST .../geo/places-search`).
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid query, 403 (`external_geo_disabled`) if external geo is off or
    /// the caller lacks read access, 404 if trip not found, 429 (`geo_rate_limited`),
    /// 503 (`geo_not_configured`, `geo_key_unreadable`, `geo_unavailable`).
    pub async fn trip_places_search(
        &self,
        container_id: &str,
        user_id: &str,
        req: &TripPlacesSearchRequest,
    ) -> Result<TripPlacesSearchResponse, AppError> {
        req.validate()?;
        let on = self.reach(user_id, container_id).await?;
        on.require(ContainerPermission::View, TRIP_GEO_READ_DENIED)?;
        let settings = self.store().get_trip_settings(container_id).await?;
        let key = self.require_active_geo_key(user_id, &settings).await?;
        let places = self
            .inner
            .geo
            .google()
            .places_search(&key, req)
            .await
            .map_err(|failure| geo_failure(&failure))?;
        Ok(TripPlacesSearchResponse { places })
    }

    /// Computes a leg route (`POST .../geo/compute-route`), calling Google Routes API when
    /// active and automatically falling back to offline Haversine + road-factor estimates when
    /// external geo is disabled or no key is configured.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid coordinates, 403/404 on access denial, 429 (`geo_rate_limited`),
    /// or 503 (`geo_key_unreadable`, `geo_unavailable`).
    pub async fn trip_compute_route(
        &self,
        container_id: &str,
        user_id: &str,
        req: &TripComputeRouteRequest,
    ) -> Result<TripComputeRouteResponse, AppError> {
        req.validate()?;
        let on = self.reach(user_id, container_id).await?;
        on.require(ContainerPermission::View, TRIP_GEO_READ_DENIED)?;
        // A flight, a ferry or a leg of no mode has no road: estimated offline, before any
        // key is chosen or any of the operator's hourly turns is spent.
        if routes_travel_mode(req.transit_mode).is_none() {
            return Ok(estimate_route_haversine(
                req.origin,
                req.destination,
                req.transit_mode,
            ));
        }
        let settings = self.store().get_trip_settings(container_id).await?;
        if !settings.allow_external_geo {
            return Ok(estimate_route_haversine(
                req.origin,
                req.destination,
                req.transit_mode,
            ));
        }
        let org_id = self.geo_org_id()?;
        let stored = self.store().org_geo_settings().await?;
        if stored.updated_at > 0 && !stored.enabled {
            return Ok(estimate_route_haversine(
                req.origin,
                req.destination,
                req.transit_mode,
            ));
        }
        let key = match self.effective_geo_key(&org_id, &stored) {
            EffectiveGeoKey::Org(key) => key,
            EffectiveGeoKey::Operator(key) => {
                self.take_operator_geo_turn(user_id, &org_id)?;
                key
            }
            EffectiveGeoKey::None => {
                return Ok(estimate_route_haversine(
                    req.origin,
                    req.destination,
                    req.transit_mode,
                ));
            }
            EffectiveGeoKey::Unreadable => return Err(geo_key_unreadable()),
        };
        self.inner
            .geo
            .google()
            .compute_route(&key, req)
            .await
            .map_err(|failure| geo_failure(&failure))
    }

    /// Proxies a same-origin Google Maps Static API PNG (`GET .../geo/static-map`).
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid `day` or when no geocoded stops exist, 403 (`external_geo_disabled`)
    /// or access denial, 404 if trip missing, 429 (`geo_rate_limited`), or
    /// 503 (`geo_not_configured`, `geo_key_unreadable`, `geo_unavailable`).
    pub async fn trip_static_map(
        &self,
        container_id: &str,
        user_id: &str,
        day_date: Option<&str>,
        width: u16,
        height: u16,
    ) -> Result<Vec<u8>, AppError> {
        if let Some(day) = day_date
            && !is_calendar_date(day)
        {
            return Err(
                AppError::bad_request("day must be a valid YYYY-MM-DD date").with_parameter("day")
            );
        }
        let on = self.reach(user_id, container_id).await?;
        on.require(ContainerPermission::View, TRIP_GEO_READ_DENIED)?;
        let settings = self.store().get_trip_settings(container_id).await?;
        let key = self.require_active_geo_key(user_id, &settings).await?;
        let stops = self.store().list_trip_stops(container_id).await?;
        let mut markers = Vec::new();
        let mut polylines = Vec::new();
        for stop in stops {
            if day_date.is_some_and(|day| stop.day_date != day) {
                continue;
            }
            if let (Some(lat), Some(lng)) = (stop.lat, stop.lng) {
                markers.push(GeoPoint { lat, lng });
            }
            if let Some(poly) = stop.route_polyline
                && !poly.is_empty()
            {
                polylines.push(poly);
            }
        }
        if markers.is_empty() && polylines.is_empty() {
            return Err(AppError::bad_request(
                "no geocoded stops or polylines are available to render a map",
            ));
        }
        let spec = StaticMapSpec {
            width,
            height,
            markers,
            polylines,
        };
        self.inner
            .geo
            .google()
            .static_map(&key, &spec)
            .await
            .map_err(|failure| geo_failure(&failure))
    }
}
