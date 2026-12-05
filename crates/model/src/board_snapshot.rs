//! What the web reads of a board as its reader opens it (`getBoardSnapshot`): the board,
//! its views, its cards, its members, what the reader may do there and the people they
//! name, in one answer.

use serde::{Deserialize, Serialize};

use crate::{Block, Card, Container, ContainerMember, ContainerPermissions, User};

/// The most people a board's snapshot tells of by name ([`BoardSnapshot::users`]): those
/// its first page of cards names first (who made the board, who made and last changed
/// each card, whom the cards are given to), then its members, each in the order of
/// their identifiers. Past it the snapshot says it told of fewer than it names
/// ([`BoardSnapshot::users_complete`]), and the rest are asked for by name
/// (`getWorkspaceUsersById`) where they are shown.
pub const SNAPSHOT_USERS_MAX: usize = 500;

/// A board as its reader opens it: what `getContainer`, `getBoardViews`, `getCards`,
/// `getMembers`, `getMyContainerPermissions` and `getWorkspaceUsersById` answer, read
/// together.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardSnapshot {
    /// The board, as `getContainer` answers it.
    pub board: Container,
    /// Its views, as `getBoardViews` lists them: the oldest first.
    pub views: Vec<Block>,
    /// The first page of its cards, as `getCards` answers it for `perPage` at its most
    /// and nothing else asked: the oldest first. A full page says there may be more,
    /// which `getCards` reads from its second page on.
    pub cards: Vec<Card>,
    /// Its members, as `getMembers` lists them.
    pub members: Vec<ContainerMember>,
    /// What the reader may do there, as `getMyContainerPermissions` answers it.
    pub permissions: ContainerPermissions,
    /// The people the board, its cards and its members name that the reader sees in the
    /// workspace, as `getWorkspaceUsersById` answers for them: who made the board, who
    /// made and last changed each card, whom the cards are given to, and the members,
    /// of the first [`SNAPSHOT_USERS_MAX`] the board names.
    pub users: Vec<User>,
    /// Whether `users` answers for everyone the board names: false where it names more
    /// than [`SNAPSHOT_USERS_MAX`] people, the rest of whom are asked for by name.
    pub users_complete: bool,
}
