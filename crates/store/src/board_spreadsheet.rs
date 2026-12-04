//! The cards of a spreadsheet's rows added to a board that is there. The rows are
//! planned first ([`fvoci_model::plan_cards`]) against the board's properties as read;
//! then, in one transaction, the board is held, its properties are checked to be those
//! still, the board's room for the cards is checked before anything is written, and the
//! properties and options the plan adds are stored with it, and the cards after its
//! last, all at once ([`crate::blocks::insert_new_cards`]).

use fvoci_model::{
    Block, CardPropertyDefinition, CardsPlan, Container, ContainerKind, SpreadsheetWarnings,
};

use crate::Store;
use crate::blocks::insert_new_cards;
use crate::card_room;
use crate::containers;
use crate::error::StoreError;
use crate::file_refs::NewBodyFiles;
use crate::notification_noting::Telling;

/// What a write of planned cards came to.
#[derive(Debug, Clone, PartialEq)]
pub enum PlannedAppend {
    /// The cards were stored.
    Stored(Box<SpreadsheetAppend>),
    /// Nothing was stored: the board's properties are no longer those the plan was made
    /// against. They are these now, to plan again against.
    Changed(Vec<CardPropertyDefinition>),
}

/// What adding a spreadsheet's cards to a board stored.
#[derive(Debug, Clone, PartialEq)]
pub struct SpreadsheetAppend {
    /// The board as it is stored after: with the properties and options the rows added.
    pub board: Container,
    /// Whether the board's properties changed.
    pub properties_changed: bool,
    /// The properties the rows added.
    pub added_property_ids: Vec<String>,
    /// The cards, in the order of the rows, as they are stored.
    pub cards: Vec<Block>,
    /// The other cards of the board the write numbered anew.
    pub renumbered: Vec<Block>,
    /// What the rows came to besides their cards.
    pub warnings: SpreadsheetWarnings,
}

impl Store {
    /// Adds the cards of `plan` to the board `board_id`, as the module says. The plan was
    /// made against the board's properties `planned_against`; where they are still the
    /// board's, the properties and options it adds are stored with it and each card goes
    /// after the board's last. Nothing is stored when the plan makes no cards.
    ///
    /// The transaction only checks and writes: the plan, which costs time in the rows,
    /// was made before it, so no writer waits on it; and the cards are written a few
    /// statements for them all, against the board read once.
    ///
    /// # Errors
    ///
    /// Returns a not-found error for a board that is not there, deleted, or not a board
    /// of cards; [`StoreError::InvalidBlock`] with [`fvoci_model::BlockError::TooManyCards`]
    /// where the board has no room for the cards, before anything is written; and the
    /// errors of storing the board and its cards. [`PlannedAppend::Changed`], with
    /// nothing stored, is a board whose properties are no longer those planned against:
    /// plan again.
    pub async fn append_planned_cards(
        &self,
        board_id: &str,
        planned_against: &[CardPropertyDefinition],
        plan: CardsPlan,
        user_id: &str,
    ) -> Result<PlannedAppend, StoreError> {
        self.transaction(async |scope| {
            containers::hold_container(scope, board_id).await?;
            let mut board = containers::get_container(scope, board_id).await?;
            if board.kind != ContainerKind::Board || board.deleted_at.is_some() {
                return Err(StoreError::not_found("boards"));
            }
            if board.card_properties != planned_against {
                return Ok(PlannedAppend::Changed(board.card_properties));
            }
            let Some(first) = plan.cards.first() else {
                // Rows that make no cards change nothing: not the properties they name either.
                return Ok(PlannedAppend::Stored(Box::new(SpreadsheetAppend {
                    board,
                    properties_changed: false,
                    added_property_ids: Vec::new(),
                    cards: Vec::new(),
                    renumbered: Vec::new(),
                    warnings: plan.warnings,
                })));
            };
            card_room::check_room(scope, board_id, plan.cards.len(), &first.id).await?;
            let properties_changed = plan.card_properties != board.card_properties;
            if properties_changed {
                board.card_properties = plan.card_properties;
                containers::insert_container(scope, &mut board, user_id).await?;
            }
            let mut made = plan.cards;
            let telling = Telling::of(scope);
            insert_new_cards(
                scope,
                &board,
                &mut made,
                user_id,
                NewBodyFiles::Recorded,
                telling,
            )
            .await?;
            let renumbered =
                card_room::take_renumbered(scope, made.iter().map(|card| card.id.as_str())).await?;
            Ok(PlannedAppend::Stored(Box::new(SpreadsheetAppend {
                board,
                properties_changed,
                added_property_ids: plan.added_property_ids,
                cards: made,
                renumbered,
                warnings: plan.warnings,
            })))
        })
        .await
    }
}
