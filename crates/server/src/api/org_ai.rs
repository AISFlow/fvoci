//! The AI assistant of an organization, for its administrators: its settings, and the
//! try of a key. A key is never answered: whether the organization has one, and the last
//! characters it is shown by.

use axum::body::Bytes;
use fvoci_model::{OrgAiSettingsChange, OrgAiSettingsView, OrgAiTestRequest, OrgAiTestResult};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::contract::params::OrgId;
use super::contract::tag;
use super::org::OrgAdmin;
use super::{ApiResult, decode_object, json_response};
use crate::app::App;
use crate::error::AppError;

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(handle_get_org_ai, handle_put_org_ai))
        .routes(routes!(handle_test_org_ai))
}

/// Decodes a body that may carry a key: what is wrong with it is said without it.
///
/// The decoder's own words repeat what they could not take (`invalid type: string
/// "sk-ant-…", expected a boolean`, or an unknown member by its name), and a key may be
/// put anywhere in a body by mistake: they are said neither in the answer nor in the
/// log.
///
/// # Errors
///
/// Returns a bad request, the same for every body that is not what `T` takes.
fn decode_keyed<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, AppError> {
    decode_object(body)
        .map_err(|_| AppError::bad_request("the request body is not what this operation takes"))
}

/// The AI assistant of an organization
///
/// Whether the organization's members may use the AI assistant, the model it asks for,
/// and whose key it uses: the organization's own (`hasOrgApiKey`, shown by `keyHint`)
/// before the server operator's (`operatorKeyAvailable`). `effectiveSource` says which
/// a request uses now. An organization that never set it has it off.
#[utoipa::path(
    get,
    path = "/org/{orgId}/ai",
    operation_id = "getOrgAiSettings",
    tag = tag::AI,
    params(OrgId),
    responses((status = 200, description = "The settings.", body = OrgAiSettingsView)),
)]
async fn handle_get_org_ai(org: OrgAdmin) -> ApiResult {
    let settings = org.app.org_ai_settings(&org.org_id).await?;
    Ok(json_response(&settings))
}

/// Set the AI assistant of an organization
///
/// `enabled` turns the assistant on or off for every member; while it is off nothing of
/// the organization is sent to the provider. `model` empty asks for the server's
/// default. `apiKey` stores a key of the organization's own, sealed with the server's
/// key (409 `secret_key_required` without one) and never answered; left out, the stored
/// key stays; `clearApiKey` true removes it, and the operator's is used if there is one.
/// What changed is written to the organization's audit log (`org_ai_updated`), by name,
/// never the key.
#[utoipa::path(
    put,
    path = "/org/{orgId}/ai",
    operation_id = "putOrgAiSettings",
    tag = tag::AI,
    params(OrgId),
    request_body = OrgAiSettingsChange,
    responses((status = 200, description = "The settings as stored.", body = OrgAiSettingsView)),
)]
async fn handle_put_org_ai(org: OrgAdmin, body: Bytes) -> ApiResult {
    let change: OrgAiSettingsChange = decode_keyed(&body)?;
    let settings = org
        .app
        .put_org_ai_settings(&org.org_id, &org.session.user_id, &change)
        .await?;
    tracing::debug!(user_id = %org.session.user_id, ?change, "the AI assistant was set");
    Ok(json_response(&settings))
}

/// Try a key of the AI assistant
///
/// Asks the provider for the model with a key, which costs no tokens: `apiKey` to try
/// one before it is stored, or, left out, the one a request would use now. `model`
/// left out tries the organization's. `outcome` says how it went; the key is not in the
/// answer. A try counts against the hourly limits of the assistant, as a request of the
/// administrator in the organization (429 `ai_rate_limited`).
#[utoipa::path(
    post,
    path = "/org/{orgId}/ai/test",
    operation_id = "testOrgAi",
    tag = tag::AI,
    params(OrgId),
    request_body = OrgAiTestRequest,
    responses((status = 200, description = "How the try went.", body = OrgAiTestResult)),
)]
async fn handle_test_org_ai(org: OrgAdmin, body: Bytes) -> ApiResult {
    let request: OrgAiTestRequest = if body.is_empty() {
        OrgAiTestRequest::default()
    } else {
        decode_keyed(&body)?
    };
    let result = org
        .app
        .test_org_ai(&org.org_id, &org.session.user_id, &request)
        .await?;
    Ok(json_response(&result))
}
