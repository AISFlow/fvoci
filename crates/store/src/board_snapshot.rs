//! What a reader reads of a board as they open it, in one snapshot: whether they are let
//! in, and if they are, the board, its views, a page of its cards, its members and the
//! people those name.
//!
//! Each part is read by the statement of the read it stands for, so that the parts are
//! what those answer: [`Store::container_access_facts`], [`Store::get_blocks`] of its
//! views, [`Store::get_listed_blocks`] of a page of its cards,
//! [`Store::effective_container_members`] and [`Store::get_users_in_sight`] by name. They
//! are read in one transaction of the handle's organization, behind its wall, where those
//! take one each. The people too, whom that read looks for across the organizations: who
//! is seen by name in a workspace is a member of it, on a container of it or wrote on
//! one, and so is found among the rows of its organization.

use std::collections::BTreeSet;

use fvoci_model::{
    Block, BlockType, Container, ContainerMember, SNAPSHOT_USERS_MAX, User, assigned_users, is_id,
};

use crate::Store;
use crate::blocks::{self, BlockFilter, ListedBlock, Paging, Previews};
use crate::container_team_access::{self, ContainerAccessFacts};
use crate::db::Scope;
use crate::directory::{Looking, Reach, Sight, push_seen};
use crate::error::StoreError;
use crate::users_by_id::found_users_by_ids;

/// How many identifiers one statement looks people up by: as many as
/// `getWorkspaceUsersById` takes at once.
const PEOPLE_AT_ONCE: usize = 200;

/// Who opens which board, and how much of it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opening<'a> {
    /// The reader.
    pub user_id: &'a str,
    /// The workspace they open it in, of the handle's organization.
    pub workspace_id: &'a str,
    /// The board.
    pub board_id: &'a str,
    /// Whom of the others the reader sees in the workspace.
    pub reach: Reach,
    /// The page of the board's cards that is read.
    pub cards: Paging,
}

/// What [`Store::board_snapshot`] read of a board its reader was let into.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardRead {
    /// The board as it is stored.
    pub board: Container,
    /// Its views, oldest first.
    pub views: Vec<Block>,
    /// The page of its cards, oldest first, without their bodies.
    pub cards: Vec<ListedBlock>,
    /// Its current members, as [`Store::effective_container_members`] lists them.
    pub members: Vec<ContainerMember>,
    /// The people the board names (its maker, the writers of the cards read, whom those
    /// are given to, its members) whom the reader sees by name in the
    /// workspace, as [`Store::get_users_in_sight`] finds them: the oldest account first.
    /// Of the first [`SNAPSHOT_USERS_MAX`] it names alone: those its cards name before
    /// its members.
    pub users: Vec<User>,
    /// Whether the board names no more than [`SNAPSHOT_USERS_MAX`] people, all of whom
    /// `users` answers for.
    pub users_complete: bool,
}

impl Store {
    /// Reads what a reader reads of a board as they open it, in one snapshot of the
    /// handle's organization (`REPEATABLE READ READ ONLY`). What lets them in is read
    /// first, as [`Store::container_access_facts`] reads it, and `let_in` decides by it;
    /// for a reader it refuses nothing on the board is read, and its refusal is
    /// answered. Whatever is read for one it lets in agrees with what it decided by.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `let_in` lets the reader into a board that is
    /// not there, [`StoreError::Corrupt`] for a stored row this server cannot read, and
    /// [`StoreError::Database`] if a statement fails.
    pub async fn board_snapshot<D, R>(
        &self,
        opening: Opening<'_>,
        let_in: impl FnOnce(&ContainerAccessFacts) -> Result<D, R>,
    ) -> Result<Result<(D, BoardRead), R>, StoreError> {
        self.read_snapshot(async |snapshot| {
            let scope = snapshot.scope();
            let facts =
                container_team_access::access_facts(scope, opening.board_id, opening.user_id)
                    .await?;
            let decided = match let_in(&facts) {
                Ok(decided) => decided,
                Err(refusal) => return Ok(Err(refusal)),
            };
            let board = facts
                .container
                .ok_or_else(|| StoreError::not_found("board"))?;
            let read = board_contents(scope, opening, board).await?;
            Ok(Ok((decided, read)))
        })
        .await
    }
}

/// What is on `board` and whom it names, read in `scope` for the reader of `opening`.
async fn board_contents(
    scope: &mut Scope<'_>,
    opening: Opening<'_>,
    board: Container,
) -> Result<BoardRead, StoreError> {
    let of_board = || BlockFilter::container(opening.board_id);
    let views = blocks::get_blocks(scope, &of_board().with_type(BlockType::View)).await?;
    let mut page = of_board().with_type(BlockType::Card);
    page.paging = Some(opening.cards);
    let cards = blocks::listed_blocks(scope, &page, Previews::Without).await?;
    let members = container_team_access::effective_members(scope, opening.board_id).await?;
    let named = named_on(&board, &cards, &members);
    let users_complete = named.len() <= SNAPSHOT_USERS_MAX;
    let told = &named[..named.len().min(SNAPSHOT_USERS_MAX)];
    let users = seen_by_name(scope, opening, told).await?;
    Ok(BoardRead {
        board,
        views,
        cards,
        members,
        users,
        users_complete,
    })
}

/// Whom the board names, each once, in the order a snapshot tells of them: first who
/// made it, who made and last changed each of `cards` and whom those are given to in
/// its properties of people ([`assigned_users`]), then its `members`; each part in the
/// order of the identifiers, so that the same board names the same people first. Only
/// identifiers: a value that is none names nobody.
fn named_on<'a>(
    board: &'a Container,
    cards: &'a [ListedBlock],
    members: &'a [ContainerMember],
) -> Vec<&'a str> {
    let mut on_cards: BTreeSet<&str> = BTreeSet::new();
    on_cards.insert(&board.created_by);
    for ListedBlock { block, .. } in cards {
        on_cards.insert(&block.created_by);
        on_cards.insert(&block.modified_by);
        if let Some(values) = block.card_values() {
            on_cards.extend(assigned_users(values, &board.card_properties));
        }
    }
    on_cards.retain(|id| is_id(id));
    let others: BTreeSet<&str> = members
        .iter()
        .map(|member| member.user_id.as_str())
        .filter(|id| is_id(id) && !on_cards.contains(id))
        .collect();
    on_cards.into_iter().chain(others).collect()
}

/// The users of `named` whom the reader of `opening` sees by name in its workspace, as
/// `getWorkspaceUsersById` finds them, read in `scope` [`PEOPLE_AT_ONCE`] at a time: the
/// oldest account first, an erased one (whose times are zero) before any.
async fn seen_by_name(
    scope: &mut Scope<'_>,
    opening: Opening<'_>,
    named: &[&str],
) -> Result<Vec<User>, StoreError> {
    let sight = Sight::InWorkspace {
        seer_id: opening.user_id,
        workspace_id: opening.workspace_id,
        reach: opening.reach,
        looking: Looking::ByName,
    };
    let mut users = Vec::with_capacity(named.len());
    for part in named.chunks(PEOPLE_AT_ONCE) {
        let ids: Vec<String> = part.iter().map(|id| (*id).to_owned()).collect();
        let found = found_users_by_ids(scope, &ids, |sql, scope| push_seen(sql, scope, sight));
        users.extend(found.await?);
    }
    // Each statement answers in this order; the parts together are put in it too.
    users.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
    Ok(users)
}

#[cfg(test)]
mod tests {
    use fvoci_model::{CardPropertyDefinition, PropertyType};
    use serde_json::json;

    use super::*;

    const MAKER: &str = "019a0000-0000-7000-8000-000000000001";
    const WRITER: &str = "019a0000-0000-7000-8000-000000000002";
    const CHANGER: &str = "019a0000-0000-7000-8000-000000000003";
    const GIVEN: &str = "019a0000-0000-7000-8000-000000000004";
    const MEMBER: &str = "019a0000-0000-7000-8000-000000000005";

    fn card(fields: serde_json::Value) -> ListedBlock {
        ListedBlock {
            block: Block {
                block_type: BlockType::Card,
                created_by: WRITER.to_owned(),
                modified_by: CHANGER.to_owned(),
                fields: serde_json::from_value(fields).expect("fields"),
                ..Block::default()
            },
            summary: fvoci_model::BodySummary::default(),
            last_comment_at: 0,
            preview: None,
        }
    }

    /// The board's maker, each card's writers, whom a card is given to in a property of
    /// people and the members are named once each; a value that is no identifier, and a
    /// property that names nobody, name nobody.
    #[test]
    fn a_board_names_its_maker_writers_assignees_and_members_once() {
        let board = Container {
            created_by: MAKER.to_owned(),
            card_properties: vec![
                CardPropertyDefinition {
                    id: "who".to_owned(),
                    property_type: PropertyType::MultiPerson,
                    ..CardPropertyDefinition::default()
                },
                CardPropertyDefinition {
                    id: "note".to_owned(),
                    property_type: PropertyType::Text,
                    ..CardPropertyDefinition::default()
                },
            ],
            ..Container::default()
        };
        let cards = [
            card(json!({"properties": {"who": [GIVEN, "nobody", ""], "note": MEMBER}})),
            card(json!({"properties": {"who": GIVEN}})),
        ];
        let members = [ContainerMember {
            container_id: String::new(),
            user_id: MEMBER.to_owned(),
            role: fvoci_model::ContainerRole::Viewer,
            synthetic: false,
            inherited_role: None,
        }];
        assert_eq!(
            named_on(&board, &cards, &members),
            [MAKER, WRITER, CHANGER, GIVEN, MEMBER]
        );
    }

    /// Whom the cards name comes before the members, though a member's identifier
    /// orders first, and a member the cards name too is named once, with them.
    #[test]
    fn a_board_names_whom_its_cards_name_before_its_members() {
        const EARLY_MEMBER: &str = "0190ffff-0000-7000-8000-000000000009";
        let board = Container {
            created_by: MAKER.to_owned(),
            ..Container::default()
        };
        let member = |user_id: &str| ContainerMember {
            container_id: String::new(),
            user_id: user_id.to_owned(),
            role: fvoci_model::ContainerRole::Viewer,
            synthetic: false,
            inherited_role: None,
        };
        let members = [member(MEMBER), member(EARLY_MEMBER), member(WRITER)];
        assert_eq!(
            named_on(&board, &[card(json!({}))], &members),
            [MAKER, WRITER, CHANGER, EARLY_MEMBER, MEMBER]
        );
    }
}
