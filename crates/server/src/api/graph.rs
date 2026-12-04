//! The knowledge graph of a workspace: what is in it the user reads, and what links it.

use fvoci_model::{
    GRAPH_DEFAULT_LIMIT, GRAPH_MAX_LIMIT, GraphKinds, OrgKind, WorkspaceGraph, is_id,
};
use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::contract::params::{GraphCenter, GraphKindsFilter, GraphLimit, MemberWorkspaceId};
use super::contract::tag;
use super::query::QueryParams;
use super::workspace::InLinked;
use super::{ApiResult, Delegated, Read, json_response};
use crate::app::{App, GraphAsked};
use crate::error::AppError;

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct GraphQuery {
    kinds: String,
    container_id: String,
    limit: String,
}

impl GraphQuery {
    /// What the query asks for, or 400 for a kind or a limit that is none.
    fn asked(self) -> Result<GraphAsked, AppError> {
        let kinds: GraphKinds = self.kinds.parse().map_err(|error| {
            AppError::bad_request(format_args!("{error}")).with_pointer("/kinds")
        })?;
        let limit = if self.limit.is_empty() {
            GRAPH_DEFAULT_LIMIT
        } else {
            self.limit
                .parse::<usize>()
                .ok()
                .filter(|limit| (1..=GRAPH_MAX_LIMIT).contains(limit))
                .ok_or_else(|| {
                    AppError::bad_request(format_args!(
                        "limit is a whole number from 1 to {GRAPH_MAX_LIMIT}"
                    ))
                    .with_pointer("/limit")
                })?
        };
        let center = (!self.container_id.is_empty()).then_some(self.container_id);
        Ok(GraphAsked {
            kinds,
            center,
            limit,
        })
    }
}

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new().routes(routes!(handle_get_workspace_graph))
}

/// The knowledge graph of a workspace
///
/// The boards, wikis and courses of this workspace the user reads (as `getCard`,
/// `getPage` and `getUnit` ask), the cards, pages and units on them, and the edges
/// between those: what the body of one, or of a comment on it, names (`body_link`, to a
/// card, a page or a unit by a reference, or to a board by a board view of one of its
/// views), and what a card relation of a card names (`card_relation`, with its
/// `relationKind`). A diary and its entries are never in it, nor a template, a card that
/// is a template of its board's cards, or anything in the trash; an edge is told only
/// between two nodes of the answer. The workspace of the user's own space has no graph
/// (404, as a workspace the user is no member of).
///
/// At most `limit` nodes: the cards, pages and units the most linked first, then those
/// changed last, each with its container, then the other containers. `truncated` says
/// whether there was more to show than that, of what the user reads: a graph of one
/// container (`containerId`) or of fewer kinds (`kinds`) shows more of it.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/graph",
    operation_id = "getWorkspaceGraph",
    tag = tag::REFERENCES,
    params(MemberWorkspaceId, GraphKindsFilter, GraphCenter, GraphLimit),
    responses((status = 200, description = "The graph.", body = WorkspaceGraph)),
)]
async fn handle_get_workspace_graph(
    Delegated(InLinked(ws), ..): Delegated<Read, InLinked>,
    QueryParams(query): QueryParams<GraphQuery>,
) -> ApiResult {
    if ws.kind == OrgKind::Personal {
        return Err(AppError::not_found("workspace"));
    }
    let asked = query.asked()?;
    // What has not the form of an identifier names nothing, and is answered so.
    let graph = match &asked.center {
        Some(center) if !is_id(center) => None,
        _ => {
            ws.app
                .workspace_graph(&ws.caller.user_id, &ws.workspace_id, &asked)
                .await?
        }
    };
    let graph = graph.ok_or_else(|| AppError::not_found("container"))?;
    Ok(json_response(&graph))
}
