//! Personal `.ics` calendar subscription management (`/users/me/calendar-feed`) and the
//! secret-token live RFC 5545 feed (`/calendar/{token}.ics`).

use axum::Extension;
use axum::extract::rejection::RawPathParamsRejection;
use axum::extract::{RawPathParams, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderValue, StatusCode};
use axum::response::IntoResponse;
use fvoci_model::{CalendarFeedStatus, IssuedCalendarFeed};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::auth::address_of;
use super::contract::params::CalendarFeedToken;
use super::contract::tag;
use super::{ApiResult, RequiredSession, created, json_response, no_content};
use crate::app::App;
use crate::client_address::ClientAddress;
use crate::error::AppError;

/// Media type of an RFC 5545 iCalendar response.
const ICS_CONTENT_TYPE: &str = "text/calendar; charset=utf-8";

/// Authenticated routes for managing the signed-in user's calendar feed token.
pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new().routes(routes!(
        handle_get_calendar_feed,
        handle_create_calendar_feed,
        handle_delete_calendar_feed
    ))
}

/// Unauthenticated secret-token route serving the live `.ics` calendar feed.
pub(super) fn feed_routes() -> OpenApiRouter<App> {
    OpenApiRouter::new().routes(routes!(handle_get_calendar_feed_ics))
}

/// Status of the signed-in user's personal calendar feed
///
/// Returns whether a calendar subscription token is active along with its `createdAt` and
/// `lastUsedAt` timestamps. Never returns the plaintext token or subscription URL.
#[utoipa::path(
    get,
    path = "/users/me/calendar-feed",
    operation_id = "getCalendarFeed",
    tag = tag::USERS,
    responses((status = 200, description = "Calendar subscription status.", body = CalendarFeedStatus)),
)]
async fn handle_get_calendar_feed(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
) -> ApiResult {
    let status = app.calendar_feed_status(&session.user_id).await?;
    Ok(json_response(&status))
}

/// Create or rotate the signed-in user's personal calendar feed link
///
/// Generates a fresh 256-bit secret token, immediately invalidating any previously issued
/// calendar subscription URL, and returns the `https://` and `webcal://` subscription
/// URLs once. Only the SHA-256 hex digest is stored on the server.
#[utoipa::path(
    post,
    path = "/users/me/calendar-feed",
    operation_id = "createCalendarFeed",
    tag = tag::USERS,
    responses((status = 201, description = "The newly issued calendar subscription URLs, shown once.", body = IssuedCalendarFeed)),
)]
async fn handle_create_calendar_feed(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
) -> ApiResult {
    let issued = app.create_calendar_feed(&session.user_id).await?;
    Ok(created(&issued))
}

/// Revoke the signed-in user's personal calendar feed link
///
/// Immediately deletes the active subscription token. Any subsequent requests to the old
/// `.ics` URL answer `404 Not Found`.
#[utoipa::path(
    delete,
    path = "/users/me/calendar-feed",
    operation_id = "deleteCalendarFeed",
    tag = tag::USERS,
    responses((status = 204, description = "The calendar subscription link was revoked.")),
)]
async fn handle_delete_calendar_feed(
    State(app): State<App>,
    RequiredSession(session): RequiredSession,
) -> ApiResult {
    app.delete_calendar_feed(&session.user_id).await?;
    Ok(no_content())
}

/// Live personal RFC 5545 `.ics` calendar feed
///
/// Authenticates by the secret token in the path (without reading any session cookie) and
/// returns an RFC 5545 `VCALENDAR` containing up to 500 upcoming and recent assigned due
/// cards, readable course meetings and exams, and pending personal spaced-repetition unit
/// reviews from shared workspaces. Personal spaces, personal diaries, diary entries, and
/// SSO-walled organizations are never included. Invalid, revoked, or rotated tokens
/// uniformly answer `404 Not Found`.
#[utoipa::path(
    get,
    path = "/calendar/{token}",
    operation_id = "getCalendarFeedIcs",
    tag = tag::USERS,
    security(()),
    params(CalendarFeedToken),
    responses((
        status = 200,
        description = "RFC 5545 iCalendar feed.",
        body = String,
        content_type = "text/calendar; charset=utf-8"
    )),
)]
async fn handle_get_calendar_feed_ics(
    State(app): State<App>,
    client: Option<Extension<ClientAddress>>,
    params: Result<RawPathParams, RawPathParamsRejection>,
) -> ApiResult {
    let address = address_of(client);
    app.shared_reads().admit(address)?;
    let token = match params {
        Ok(raw) => raw
            .iter()
            .find(|(name, _)| *name == "token")
            .map(|(_, value)| value.to_owned())
            .ok_or_else(|| AppError::internal("the route names no calendar feed token"))?,
        // A path segment that is not valid UTF-8 names no valid feed token.
        Err(RawPathParamsRejection::InvalidUtf8InPathParam(_)) => String::new(),
        Err(_) => return Err(AppError::internal("the route has no path parameters")),
    };
    let Some(raw_token) = token.strip_suffix(".ics") else {
        app.shared_reads().failed(address);
        return Err(AppError::not_found("calendar feed"));
    };
    let Some(ics) = app.render_calendar_feed(raw_token).await? else {
        app.shared_reads().failed(address);
        return Err(AppError::not_found("calendar feed"));
    };
    let response = (
        StatusCode::OK,
        [
            (CONTENT_TYPE, HeaderValue::from_static(ICS_CONTENT_TYPE)),
            (CACHE_CONTROL, HeaderValue::from_static("private, no-store")),
            (
                CONTENT_DISPOSITION,
                HeaderValue::from_static("inline; filename=\"fvoci.ics\""),
            ),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        ],
        ics,
    )
        .into_response();
    Ok(response)
}
