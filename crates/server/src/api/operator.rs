//! SaaS operator compliance HTTP endpoints (`/api/v1/operator/*`).
//!
//! Every route enforces two-factor operator authentication (`users.is_admin == true` AND
//! recent `sessions.password_confirmed_at` step-up via `POST /users/me/password/confirm`, otherwise
//! `403 password_confirmation_required`), requires a non-empty `reason` (1-500 chars) on
//! subject/policy actions, records every attempt in `operator_audit_log`, and never exposes
//! customer workspace content, personal spaces, or diaries.

use axum::body::Bytes;
use axum::extract::{Extension, Path, State};
use axum::http::HeaderMap;
use fvoci_model::{
    AdminPrivilegePage, OPERATOR_REGISTER_DEFAULT_LIMIT, OPERATOR_REGISTER_MAX_LIMIT,
    OperatorAuditInspectRequest, OperatorAuditInspectResult, OperatorAuditPage, OperatorOverview,
    OperatorPolicies, OperatorPoliciesRequest, OperatorReasonRequest, OperatorSuspensionRequest,
    OperatorSuspensionResult, OperatorUserSearchRequest, OperatorUserSearchResponse,
    PersonalDataPackage, PrivacyDestructionPage,
};
use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::auth::{address_of, user_agent};
use super::contract::params::{
    OperatorOrgId, OperatorRegisterBefore, OperatorRegisterLimit, OperatorUninspectedOnly,
    OperatorUserId,
};
use super::contract::tag;
use super::query::QueryParams;
use super::{ApiResult, RequiredSession, decode_object, json_response, no_content};
use crate::app::{App, OperatorAuditFilter, OperatorContext, OperatorRegisterQuery};
use crate::client_address::ClientAddress;
use crate::error::AppError;

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(handle_operator_overview))
        .routes(routes!(handle_operator_search_users))
        .routes(routes!(handle_operator_personal_data_package))
        .routes(routes!(handle_operator_suspension))
        .routes(routes!(handle_operator_erase_user))
        .routes(routes!(handle_operator_verify_email))
        .routes(routes!(handle_operator_release_sso))
        .routes(routes!(handle_operator_list_audit))
        .routes(routes!(handle_operator_inspect_audit))
        .routes(routes!(handle_operator_list_privileges))
        .routes(routes!(handle_operator_list_destructions))
        .routes(routes!(handle_operator_update_policies))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RegisterListQuery {
    pub(super) limit: String,
    pub(super) before: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct AuditListQuery {
    limit: String,
    before: String,
    uninspected_only: String,
}

pub(super) fn parse_limit(raw: &str) -> Result<u32, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(OPERATOR_REGISTER_DEFAULT_LIMIT);
    }
    let parsed = trimmed.parse::<u32>().map_err(|_| {
        AppError::bad_request("limit must be a positive integer").with_parameter("limit")
    })?;
    if parsed == 0 || parsed > OPERATOR_REGISTER_MAX_LIMIT {
        return Err(AppError::bad_request(format!(
            "limit must be between 1 and {OPERATOR_REGISTER_MAX_LIMIT}"
        ))
        .with_parameter("limit"));
    }
    Ok(parsed)
}

pub(super) fn parse_before(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn parse_uninspected_only(raw: &str) -> Result<OperatorAuditFilter, AppError> {
    match raw.trim() {
        "" | "false" => Ok(OperatorAuditFilter::All),
        "true" => Ok(OperatorAuditFilter::UninspectedOnly),
        _ => Err(
            AppError::bad_request("uninspectedOnly must be true or false")
                .with_parameter("uninspectedOnly"),
        ),
    }
}

pub(super) fn client_ip_text(client: Option<Extension<ClientAddress>>) -> String {
    address_of(client).map_or_default(|ip| ip.to_string())
}

/// Operator compliance overview
///
/// Returns active/suspended/pending-deletion user counts, shared organization count
/// (personal spaces are never counted), uninspected audit count, and active policy versions.
/// Requires an instance administrator session with recent password confirmation
/// (`confirmPassword`); otherwise returns 403 (`admin_required` or
/// `password_confirmation_required`).
#[utoipa::path(
    get,
    path = "/operator/overview",
    operation_id = "operatorOverview",
    tag = tag::OPERATOR,
    responses((status = 200, description = "Operator compliance overview.", body = OperatorOverview)),
)]
async fn handle_operator_overview(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    Ok(json_response(&app.operator_overview().await?))
}

/// Search data subject accounts
///
/// Searches non-erased accounts by identifier, username, email, or display name using POST
/// so PII queries are never logged in URLs. Returns account metadata and shared
/// organization memberships only (never personal spaces, diaries, or customer content).
/// Requires a non-empty `reason` (1-500 chars) and records every call in `operator_audit_log`.
#[utoipa::path(
    post,
    path = "/operator/users/search",
    operation_id = "operatorSearchUsers",
    tag = tag::OPERATOR,
    request_body = OperatorUserSearchRequest,
    responses((status = 200, description = "Matching accounts.", body = OperatorUserSearchResponse)),
)]
async fn handle_operator_search_users(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let request: OperatorUserSearchRequest = decode_object(&body)?;
    let ip = client_ip_text(client);
    let ua = user_agent(&headers);
    let ctx = OperatorContext {
        actor_user_id: &session.user_id,
        client_ip: &ip,
        user_agent: &ua,
    };
    Ok(json_response(
        &app.operator_search_users(&ctx, &request).await?,
    ))
}

/// Export a data subject's personal data package
///
/// Generates a PIPA Article 35 personal data metadata package for `userId` (account
/// metadata, OIDC identities, session metadata without hashes, API token metadata without
/// hashes, consent history, and shared organization/workspace memberships only; personal
/// spaces, diaries, and customer content are excluded). Requires a non-empty `reason`.
#[utoipa::path(
    post,
    path = "/operator/users/{userId}/personal-data-package",
    operation_id = "operatorGetPersonalDataPackage",
    tag = tag::OPERATOR,
    params(OperatorUserId),
    request_body = OperatorReasonRequest,
    responses((status = 200, description = "Personal data package.", body = PersonalDataPackage)),
)]
async fn handle_operator_personal_data_package(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    Path(user_id): Path<String>,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let request: OperatorReasonRequest = decode_object(&body)?;
    let ip = client_ip_text(client);
    let ua = user_agent(&headers);
    let ctx = OperatorContext {
        actor_user_id: &session.user_id,
        client_ip: &ip,
        user_agent: &ua,
    };
    Ok(json_response(
        &app.operator_personal_data_package(&ctx, &user_id, &request.reason)
            .await?,
    ))
}

/// Suspend or resume personal data processing for an account
///
/// Sets or clears `processing_suspended_at` under PIPA Article 37. Suspending ends active
/// sessions and WebSocket connections and blocks general API, workspace, container, MCP,
/// and WebSocket access with 403 (`processing_suspended`), while keeping `getMe`,
/// `getMyPersonalData`, `reconsent`, account deletion, and `logout` accessible.
#[utoipa::path(
    post,
    path = "/operator/users/{userId}/suspension",
    operation_id = "operatorSetUserSuspension",
    tag = tag::OPERATOR,
    params(OperatorUserId),
    request_body = OperatorSuspensionRequest,
    responses((status = 200, description = "Updated processing suspension state.", body = OperatorSuspensionResult)),
)]
async fn handle_operator_suspension(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    Path(user_id): Path<String>,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let request: OperatorSuspensionRequest = decode_object(&body)?;
    let ip = client_ip_text(client);
    let ua = user_agent(&headers);
    let ctx = OperatorContext {
        actor_user_id: &session.user_id,
        client_ip: &ip,
        user_agent: &ua,
    };
    Ok(json_response(
        &app.operator_set_suspension(&ctx, &user_id, &request)
            .await?,
    ))
}

/// Immediately erase an account
///
/// Erases `userId` immediately while enforcing `last_admin` and `last_org_admin`
/// invariants, removing personal spaces and PII, and atomically recording
/// `privacy_destruction_log` (0% PII) and `operator_audit_log`.
#[utoipa::path(
    post,
    path = "/operator/users/{userId}/erase",
    operation_id = "operatorEraseUser",
    tag = tag::OPERATOR,
    params(OperatorUserId),
    request_body = OperatorReasonRequest,
    responses((status = 204, description = "The account was erased.")),
)]
async fn handle_operator_erase_user(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    Path(user_id): Path<String>,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let request: OperatorReasonRequest = decode_object(&body)?;
    let ip = client_ip_text(client);
    let ua = user_agent(&headers);
    let ctx = OperatorContext {
        actor_user_id: &session.user_id,
        client_ip: &ip,
        user_agent: &ua,
    };
    app.operator_erase_user(&ctx, &user_id, &request.reason)
        .await?;
    Ok(no_content())
}

/// Verify an account's email address
///
/// Confirms a pending registration by ID or marks an active user's email address verified
/// without mail delivery, recording the action in `operator_audit_log`.
#[utoipa::path(
    post,
    path = "/operator/users/{userId}/verify-email",
    operation_id = "operatorVerifyUserEmail",
    tag = tag::OPERATOR,
    params(OperatorUserId),
    request_body = OperatorReasonRequest,
    responses((status = 204, description = "The account's email address is verified.")),
)]
async fn handle_operator_verify_email(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    Path(user_id): Path<String>,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let request: OperatorReasonRequest = decode_object(&body)?;
    let ip = client_ip_text(client);
    let ua = user_agent(&headers);
    let ctx = OperatorContext {
        actor_user_id: &session.user_id,
        client_ip: &ip,
        user_agent: &ua,
    };
    app.operator_verify_email(&ctx, &user_id, &request.reason)
        .await?;
    Ok(no_content())
}

/// Release SSO enforcement for a shared organization
///
/// Clears `sso_required` on a live shared organization so administrators can regain access
/// when their identity provider is unavailable. Personal spaces return 404.
#[utoipa::path(
    post,
    path = "/operator/orgs/{orgId}/release-sso",
    operation_id = "operatorReleaseOrgSso",
    tag = tag::OPERATOR,
    params(OperatorOrgId),
    request_body = OperatorReasonRequest,
    responses((status = 204, description = "SSO enforcement was released.")),
)]
async fn handle_operator_release_sso(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    Path(org_id): Path<String>,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let request: OperatorReasonRequest = decode_object(&body)?;
    let ip = client_ip_text(client);
    let ua = user_agent(&headers);
    let ctx = OperatorContext {
        actor_user_id: &session.user_id,
        client_ip: &ip,
        user_agent: &ua,
    };
    app.operator_release_sso(&ctx, &org_id, &request.reason)
        .await?;
    Ok(no_content())
}

/// List operator audit register entries
///
/// Returns one page of `operator_audit_log` (newest first, 2-year retention under PIPA
/// Safety Measures Article 8), optionally narrowed to uninspected entries.
///
/// Reading this register intentionally does not insert an `operator_audit_log` row, so
/// inspecting uninspected entries during monthly review does not generate infinite
/// self-referential uninspected rows.
#[utoipa::path(
    get,
    path = "/operator/registers/audit",
    operation_id = "operatorListAuditRegister",
    tag = tag::OPERATOR,
    params(OperatorRegisterLimit, OperatorRegisterBefore, OperatorUninspectedOnly),
    responses((status = 200, description = "One page of operator audit log entries.", body = OperatorAuditPage)),
)]
async fn handle_operator_list_audit(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    QueryParams(query): QueryParams<AuditListQuery>,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let limit = parse_limit(&query.limit)?;
    let filter = parse_uninspected_only(&query.uninspected_only)?;
    let page = app
        .operator_list_audit(
            OperatorRegisterQuery {
                limit,
                before: parse_before(&query.before),
            },
            filter,
        )
        .await?;
    Ok(json_response(&page))
}

/// Sign off monthly inspection of operator audit entries
///
/// Marks uninspected `operator_audit_log` entries up to and including `upToId` as
/// inspected (permitted once per entry by the database immutability trigger) and records
/// the inspection sign-off in `operator_audit_log`.
#[utoipa::path(
    post,
    path = "/operator/registers/audit/inspect",
    operation_id = "operatorInspectAuditRegister",
    tag = tag::OPERATOR,
    request_body = OperatorAuditInspectRequest,
    responses((status = 200, description = "Monthly inspection sign-off result.", body = OperatorAuditInspectResult)),
)]
async fn handle_operator_inspect_audit(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let request: OperatorAuditInspectRequest = decode_object(&body)?;
    let ip = client_ip_text(client);
    let ua = user_agent(&headers);
    let ctx = OperatorContext {
        actor_user_id: &session.user_id,
        client_ip: &ip,
        user_agent: &ua,
    };
    Ok(json_response(
        &app.operator_inspect_audit(&ctx, &request).await?,
    ))
}

/// List administrator privilege register entries
///
/// Returns one page of `admin_privilege_log` (newest first, 3-year retention under PIPA
/// Safety Measures Article 5) and records `list_privilege_register` in
/// `operator_audit_log` before returning data.
#[utoipa::path(
    get,
    path = "/operator/registers/privileges",
    operation_id = "operatorListPrivilegeRegister",
    tag = tag::OPERATOR,
    params(OperatorRegisterLimit, OperatorRegisterBefore),
    responses((status = 200, description = "One page of administrator privilege entries.", body = AdminPrivilegePage)),
)]
async fn handle_operator_list_privileges(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    QueryParams(query): QueryParams<RegisterListQuery>,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let limit = parse_limit(&query.limit)?;
    let ip = client_ip_text(client);
    let ua = user_agent(&headers);
    let ctx = OperatorContext {
        actor_user_id: &session.user_id,
        client_ip: &ip,
        user_agent: &ua,
    };
    let page = app
        .operator_list_privileges(
            &ctx,
            OperatorRegisterQuery {
                limit,
                before: parse_before(&query.before),
            },
        )
        .await?;
    Ok(json_response(&page))
}

/// List personal data destruction register entries
///
/// Returns one page of `privacy_destruction_log` (newest first, 3-year retention under
/// PIPA Article 21; contains irreversible SHA-256 reference keys and counts only, 0% PII).
#[utoipa::path(
    get,
    path = "/operator/registers/destructions",
    operation_id = "operatorListDestructionRegister",
    tag = tag::OPERATOR,
    params(OperatorRegisterLimit, OperatorRegisterBefore),
    responses((status = 200, description = "One page of privacy destruction entries.", body = PrivacyDestructionPage)),
)]
async fn handle_operator_list_destructions(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    QueryParams(query): QueryParams<RegisterListQuery>,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let limit = parse_limit(&query.limit)?;
    let page = app
        .operator_list_destructions(OperatorRegisterQuery {
            limit,
            before: parse_before(&query.before),
        })
        .await?;
    Ok(json_response(&page))
}

/// Update active policy versions
///
/// Updates `termsVersion` and `privacyVersion` on `instance`, immediately reflected in
/// `getClientConfig`, and records the change in `operator_audit_log`.
#[utoipa::path(
    put,
    path = "/operator/policies",
    operation_id = "operatorUpdatePolicies",
    tag = tag::OPERATOR,
    request_body = OperatorPoliciesRequest,
    responses((status = 200, description = "Updated active policy versions.", body = OperatorPolicies)),
)]
async fn handle_operator_update_policies(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult {
    app.require_operator_step_up(&session).await?;
    let request: OperatorPoliciesRequest = decode_object(&body)?;
    let ip = client_ip_text(client);
    let ua = user_agent(&headers);
    let ctx = OperatorContext {
        actor_user_id: &session.user_id,
        client_ip: &ip,
        user_agent: &ua,
    };
    Ok(json_response(
        &app.operator_update_policies(&ctx, &request).await?,
    ))
}
