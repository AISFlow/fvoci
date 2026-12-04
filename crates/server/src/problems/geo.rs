//! The descriptions of the reasons of the Google Maps geo proxy.

use crate::error::Reason;

/// The descriptions of the reasons of the Google Maps geo proxy.
pub(super) fn describe_geo(reason: Reason) -> Option<&'static str> {
    Some(match reason {
        Reason::ExternalGeoDisabled => {
            "Status 403 from `searchTripPlaces`, `computeTripRoute`, and `getTripStaticMap`: \
             external geo proxy requests are turned off for this trip (`allowExternalGeo`) or \
             by the organization's administrators (`putOrgGeoSettings`). In a user's personal \
             space `allowExternalGeo` defaults to off until turned on explicitly. Nothing was \
             sent to Google Maps."
        }
        Reason::GeoNotConfigured => {
            "Status 503 from `searchTripPlaces`, `computeTripRoute`, and `getTripStaticMap`: \
             neither the organization (`putOrgGeoSettings`) nor the server's operator \
             (`FVOCI_GOOGLE_MAPS_API_KEY`) configured a Google Maps API key. Nothing was sent."
        }
        Reason::GeoKeyUnreadable => {
            "Status 503 from `searchTripPlaces`, `computeTripRoute`, and `getTripStaticMap`: \
             the organization's sealed Google Maps API key could not be opened with the \
             server's current `FVOCI_SECRET_KEY`. The operator's key is not used in its place. \
             An administrator stores the key again."
        }
        Reason::GeoRateLimited => {
            "Status 429 from `searchTripPlaces`, `computeTripRoute`, and `getTripStaticMap`: \
             the user (`geo_requests_per_user_hour`) or organization \
             (`geo_requests_per_org_hour`) reached the hourly limit for the operator's Google \
             Maps API key. `Retry-After` says when there is room again."
        }
        Reason::GeoUnavailable => {
            "Status 503 from `searchTripPlaces`, `computeTripRoute`, and `getTripStaticMap`: \
             Google Maps Platform could not be reached, did not answer in time, or returned \
             an invalid response. Try again later."
        }
        _ => return None,
    })
}
