//! A board as its reader opens it, read at once (`getBoardSnapshot`).

use axum::extract::Path;
use fvoci_model::BoardSnapshot;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::contract::params::{BoardId, MemberWorkspaceId};
use super::contract::tag;
use super::workspace::InWorkspace;
use super::{ApiResult, json_response};
use crate::app::App;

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
/// (`users`) as `getWorkspaceUsersById` answers for them, oldest account first: who
/// made the board, who made and last changed each card of the page, whom those are
/// given to in its properties of people, and its members. Whom the user does not see
/// there is left out, as one who does not exist.
///
/// For whoever may read the board and list its members, decided in the same snapshot,
/// as `getBoardViews`, `getCards` and `getMembers` decide it: whoever works in the
/// workspace reads an open board without joining it; 404 for a board that is not there
/// for the user (none, one of another workspace, another kind of container, one they do
/// not see, or one they only manage), 403 for one they see without the permission. A
/// session's alone, as `getMembers` is: a personal API token is refused (403, reason
/// `token_forbidden_endpoint`).
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/boards/{boardId}/snapshot",
    operation_id = "getBoardSnapshot",
    tag = tag::CONTAINERS,
    params(MemberWorkspaceId, BoardId),
    responses((
        status = 200,
        description = "The board, its views, cards and members, what the user may do there, and the people these name.",
        body = BoardSnapshot,
    )),
)]
async fn handle_get_board_snapshot(
    ws: InWorkspace,
    Path((_, board_id)): Path<(String, String)>,
) -> ApiResult {
    let snapshot = ws
        .app
        .board_snapshot(&ws.caller.user_id, &ws.workspace_id, ws.actor(), &board_id)
        .await?;
    Ok(json_response(&snapshot))
}
