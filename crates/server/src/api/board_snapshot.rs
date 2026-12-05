//! A board as its reader opens it, read at once (`getBoardSnapshot`).

use axum::extract::Path;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, VARY};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use fvoci_model::BoardSnapshot;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::ApiResult;
use super::contract::params::{BoardId, MemberWorkspaceId, SnapshotIfNoneMatch};
use super::contract::tag;
use super::etag;
use super::workspace::InWorkspace;
use crate::app::App;
use crate::error::AppError;

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new().routes(routes!(handle_get_board_snapshot))
}

/// A board as its reader opens it
///
/// What a client reads of a board on opening it, in one answer read in one snapshot of
/// the database: the board (`board`) as `getContainer` answers it; its views (`views`)
/// as `getBoardViews` lists them, oldest first; the first page of its cards (`cards`)
/// as `getCards` answers it for `perPage` 1000 and nothing else asked, oldest first,
/// where a full page says there may be more, which `getCards` reads from `page` 1 on;
/// its members (`members`) as `getMembers` lists them to the user; what the user may do
/// there (`permissions`) as `getMyContainerPermissions` says; and the people these name
/// (`users`) as `getWorkspaceUsersById` answers for them: who made the board, who made
/// and last changed each card of the page, whom those are given to in its properties of
/// people, then its members, each in the order of their identifiers. Whom the user does
/// not see there is left out, as one who does not exist. At most 500 people are told of:
/// past them `usersComplete` is false, and the rest are asked for by name
/// (`getWorkspaceUsersById`) where they are shown.
///
/// For whoever may read the board and list its members, decided in the same snapshot,
/// as `getBoardViews`, `getCards` and `getMembers` decide it: whoever works in the
/// workspace reads an open board without joining it; 404 for a board that is not there
/// for the user (none, one of another workspace, another kind of container, one they do
/// not see, or one they only manage), 403 for one they see without the permission. A
/// session's alone, as `getMembers` is: a personal API token is refused (403, reason
/// `token_forbidden_endpoint`).
///
/// Every answer carries a strong `ETag`, the digest of the snapshot's JSON and of the
/// user it was read for: a change of anything the snapshot tells the user (a card, a
/// member's name, a permission, whom the user sees) is another tag. A request whose
/// `If-None-Match` names the tag of the snapshot as it reads now is answered 304 with no
/// body, once the snapshot is read and the user's access decided as above. The answer is
/// the user's alone and is checked again each time it is used (`Cache-Control: private,
/// no-cache`, `Vary: Cookie, Authorization`).
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/boards/{boardId}/snapshot",
    operation_id = "getBoardSnapshot",
    tag = tag::CONTAINERS,
    params(MemberWorkspaceId, BoardId, SnapshotIfNoneMatch),
    responses(
        (
            status = 200,
            description = "The board, its views, cards and members, what the user may do there, and the people these name.",
            body = BoardSnapshot,
            headers(
                ("ETag" = String, description = "The strong tag of the snapshot as it was read for the user."),
                ("Cache-Control" = String, description = "`private, no-cache`: the user's alone, checked again each time it is used."),
                ("Vary" = String, description = "`Cookie, Authorization`."),
            ),
        ),
        (
            status = 304,
            description = "The snapshot reads as the one whose tag `If-None-Match` names. No body.",
            headers(
                ("ETag" = String, description = "The strong tag of the snapshot, the one asked about."),
                ("Cache-Control" = String, description = "`private, no-cache`."),
                ("Vary" = String, description = "`Cookie, Authorization`."),
            ),
        ),
    ),
)]
async fn handle_get_board_snapshot(
    ws: InWorkspace,
    Path((_, board_id)): Path<(String, String)>,
    asked: HeaderMap,
) -> ApiResult {
    let snapshot = ws
        .app
        .board_snapshot(&ws.caller.user_id, &ws.workspace_id, ws.actor(), &board_id)
        .await?;
    let body = serde_json::to_vec(&snapshot).map_err(AppError::internal)?;
    let tag = etag::strong(&[ws.caller.user_id.as_bytes(), &body]);
    let mut response = if etag::if_none_match_matches(&asked, &tag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        (
            [(CONTENT_TYPE, HeaderValue::from_static("application/json"))],
            body,
        )
            .into_response()
    };
    kept_by_the_user_alone(&mut response, &tag)?;
    Ok(response)
}

/// Tells `response` as the user's alone, to be checked again under `tag` each time it is
/// used.
fn kept_by_the_user_alone(response: &mut Response, tag: &str) -> Result<(), AppError> {
    let headers = response.headers_mut();
    headers.insert(
        ETAG,
        HeaderValue::from_str(tag).map_err(AppError::internal)?,
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    headers.insert(VARY, HeaderValue::from_static("Cookie, Authorization"));
    Ok(())
}
