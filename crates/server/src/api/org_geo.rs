//! Organization-level Google Maps Platform BYOK settings (`/org/{orgId}/geo-settings`),
//! accessible to shared organization administrators only.
//!
//! Plaintext Google Maps API keys are never echoed in responses, error messages, or logs.

use axum::body::Bytes;
use fvoci_model::{OrgGeoSettingsChange, OrgGeoSettingsView};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::contract::params::OrgId;
use super::contract::tag;
use super::org::OrgAdmin;
use super::{ApiResult, decode_object, json_response};
use crate::app::App;
use crate::error::AppError;

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new().routes(routes!(
        handle_get_org_geo_settings,
        handle_put_org_geo_settings,
        handle_delete_org_geo_settings
    ))
}

/// Decodes a body that may carry a secret API key without echoing field values on error.
fn decode_keyed<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, AppError> {
    decode_object(body)
        .map_err(|_| AppError::bad_request("the request body is not what this operation takes"))
}

/// Organization Google Maps proxy settings
///
/// Returns whether external Google Maps proxy features are enabled for this organization,
/// whether an organization-owned BYOK key is stored (`hasOrgApiKey`, masked suffix in
/// `keyHint`), whether an operator fallback key is configured (`operatorKeyAvailable`), and
/// which source is active (`effectiveSource`). Plaintext API keys are never returned.
#[utoipa::path(
    get,
    path = "/org/{orgId}/geo-settings",
    operation_id = "getOrgGeoSettings",
    tag = tag::TRIPS,
    params(OrgId),
    responses((status = 200, description = "Organization Google Maps settings.", body = OrgGeoSettingsView)),
)]
async fn handle_get_org_geo_settings(org: OrgAdmin) -> ApiResult {
    let settings = org.app.org_geo_settings(&org.org_id).await?;
    Ok(json_response(&settings))
}

/// Update organization Google Maps proxy settings
///
/// Sets whether external Google Maps proxy calls are enabled and optionally seals a
/// BYOK `apiKey` using `FVOCI_SECRET_KEY` (409 `secret_key_required` if the server has no
/// secret key). Omitting `apiKey` keeps the stored key; setting `clearApiKey` removes it
/// so the operator fallback key (if any) applies. Changes are audited under `org_geo_updated`
/// without recording any key material.
#[utoipa::path(
    put,
    path = "/org/{orgId}/geo-settings",
    operation_id = "putOrgGeoSettings",
    tag = tag::TRIPS,
    params(OrgId),
    request_body = OrgGeoSettingsChange,
    responses((status = 200, description = "Updated organization Google Maps settings.", body = OrgGeoSettingsView)),
)]
async fn handle_put_org_geo_settings(org: OrgAdmin, body: Bytes) -> ApiResult {
    let change: OrgGeoSettingsChange = decode_keyed(&body)?;
    let settings = org
        .app
        .put_org_geo_settings(&org.org_id, &org.session.user_id, &change)
        .await?;
    tracing::debug!(user_id = %org.session.user_id, ?change, "organization geo settings updated");
    Ok(json_response(&settings))
}

/// Reset organization Google Maps proxy settings
///
/// Removes the organization's stored `org_geo_settings` row and clears any sealed BYOK
/// API key, reverting to server defaults (`operator` key if configured, otherwise `none`).
#[utoipa::path(
    delete,
    path = "/org/{orgId}/geo-settings",
    operation_id = "deleteOrgGeoSettings",
    tag = tag::TRIPS,
    params(OrgId),
    responses((status = 200, description = "Reset organization Google Maps settings.", body = OrgGeoSettingsView)),
)]
async fn handle_delete_org_geo_settings(org: OrgAdmin) -> ApiResult {
    let settings = org
        .app
        .delete_org_geo_settings(&org.org_id, &org.session.user_id)
        .await?;
    Ok(json_response(&settings))
}
