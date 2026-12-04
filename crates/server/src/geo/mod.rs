//! Server-side Google Maps Platform proxy (`Places`, `Routes`, `Static Maps`) and
//! sliding-window hourly rate limits when consuming the operator key.
//!
//! All outbound calls enforce SSRF-locked base URLs, 8-second timeouts, disabled redirects,
//! disabled env proxies, and strict response byte caps so browsers never relax CSP.

mod google;

pub(crate) use google::{GeoFailure, GoogleMaps, StaticMapSpec, routes_travel_mode};

use crate::ai::HourlyLimits;
use crate::config::geo::GeoService;

/// Server-side Google Maps Platform proxy handle held by [`crate::App`].
#[derive(Debug)]
pub(crate) struct GeoProxy {
    google: GoogleMaps,
    service: GeoService,
    limits: HourlyLimits,
}

impl GeoProxy {
    /// Builds the geo proxy from checked [`GeoService`] configuration.
    ///
    /// # Errors
    ///
    /// Returns an error if the HTTP client TLS stack cannot be initialized.
    pub(crate) fn new(service: GeoService) -> anyhow::Result<Self> {
        Ok(Self {
            google: GoogleMaps::new(&service)?,
            limits: HourlyLimits::new(service.per_user_hour, service.per_org_hour),
            service,
        })
    }

    /// Outbound Google Maps Platform client.
    pub(crate) fn google(&self) -> &GoogleMaps {
        &self.google
    }

    /// Checked configuration (endpoints, optional operator key, timeout).
    pub(crate) fn service(&self) -> &GeoService {
        &self.service
    }

    /// Sliding-window hourly rate limiter applied when consuming the operator key.
    pub(crate) fn limits(&self) -> &HourlyLimits {
        &self.limits
    }
}
