//! Opening a board: what the web reads of it at once ([`App::board_snapshot`]).

use fvoci_model::{Block, BoardSnapshot, Card, WorkspaceRole};
use fvoci_store::{BoardRead, ContainerAccessFacts, Opening, Paging};

use super::reached::require_granted;
use super::{App, MAX_PER_PAGE, members_as_told};
use crate::auth::now_millis;
use crate::error::AppError;
use crate::permissions::{self, Actor, ContainerFacts, ContainerPermission, ContainerScope, Grant};

/// The page of a board's cards its reader opens it with: the first, as long as
/// `getCards` makes one ([`MAX_PER_PAGE`]), which is how the web reads a board's cards.
const FIRST_CARDS: Paging = Paging {
    page: 0,
    per_page: MAX_PER_PAGE,
};

/// What a reader who may not read a board is told by `getBoardViews`, which the
/// snapshot answers as.
const VIEW_DENIED: &str = "access denied to board";

/// What a reader who may not list a board's members is told by `getMembers`.
const MEMBERS_DENIED: &str = "access denied to board members";

impl App {
    /// What `user_id`, who is `actor` in the workspace `workspace_id`, reads of the board
    /// `board_id` as they open it, read in one snapshot of the database: the board as
    /// `getContainer` answers it, its views as `getBoardViews` lists them, the first
    /// page of its cards as `getCards` gives it for the most a page holds, its members
    /// as `getMembers` lists them to the reader, what they may do there as
    /// `getMyContainerPermissions` says, and the people these name whom the reader sees,
    /// as `getWorkspaceUsersById` answers for them.
    ///
    /// Whether the reader is let in is decided in the same snapshot, by the facts
    /// [`App::container_access`] reads: what is answered is what that decision lets
    /// them read.
    ///
    /// # Errors
    ///
    /// Returns not found (the board) for a board that is not there for the reader (none
    /// by that identifier, of another workspace, of another kind than a board, one they
    /// do not see, or one they only manage, whose content is not there for them), and
    /// 403 for one they see without the permission to read it or list its members, as
    /// `getBoardViews`, `getCards` and `getMembers` answer them (`require_granted`).
    /// Returns the store's error if it cannot be read.
    pub async fn board_snapshot(
        &self,
        user_id: &str,
        workspace_id: &str,
        actor: Actor,
        board_id: &str,
    ) -> Result<BoardSnapshot, AppError> {
        let role = actor.workspace.unwrap_or(WorkspaceRole::Guest);
        let opening = Opening {
            user_id,
            workspace_id,
            board_id,
            reach: permissions::people_reach(role),
            cards: FIRST_CARDS,
        };
        let (grant, read) = self
            .store()
            .board_snapshot(opening, |facts| self.let_into_board(user_id, actor, facts))
            .await??;
        let BoardRead {
            board,
            views,
            cards,
            mut members,
            users,
            users_complete,
        } = read;
        let now = now_millis();
        let cards = cards
            .iter()
            .map(|listed| Self::card_of_listed(listed, now))
            .collect::<Result<Vec<Card>, AppError>>()?;
        members_as_told(role, &mut members);
        tracing::debug!(board_id, user_id, cards = cards.len(), "GetBoardSnapshot");
        Ok(BoardSnapshot {
            board,
            views: views.into_iter().map(Block::outward).collect(),
            cards,
            members,
            permissions: grant.to_container_permissions(),
            users,
            users_complete,
        })
    }

    /// What `user_id`, who is `actor` in the handle's workspace, may do on the board the
    /// `facts` are of, as [`App::container_access`] grants it, if that lets them read its
    /// content and list its members.
    ///
    /// # Errors
    ///
    /// Returns what [`super::Reached::require`] returns for the board's views, and then
    /// for its members.
    fn let_into_board(
        &self,
        user_id: &str,
        actor: Actor,
        facts: &ContainerAccessFacts,
    ) -> Result<Grant, AppError> {
        let grant = facts
            .container
            .as_ref()
            .filter(|container| !user_id.is_empty() && self.reaches_container(container))
            .map_or(Grant::NONE, |container| {
                permissions::grant(
                    actor,
                    ContainerFacts {
                        team_role: facts.team_role,
                        scope: ContainerScope::of(container),
                        role: facts.member.as_ref().map(|member| member.role),
                    },
                )
            });
        require_granted(grant, ContainerPermission::View, VIEW_DENIED)?;
        require_granted(grant, ContainerPermission::ListMembers, MEMBERS_DENIED)?;
        Ok(grant)
    }
}
