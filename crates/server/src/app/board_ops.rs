//! Atomic server board operations: pre-copied card duplication, multi-card view moves,
//! batch card delete/restore, fractional-indexed board views, verified card attachments,
//! and blank board scaffolding.

use std::collections::HashMap;

use fvoci_model::DuplicateAs;
use fvoci_model::{
    BlankBoardScaffolding, Block, BlockPatchBatch, BlockType, BoardLocale, BoardViewDuplicate,
    BoardViewMove, BoardViewWrite, Card, CardBatchPatch, CardMovesRequest, CardMovesResult,
    Container, ContainerKind, ContainersAndBlocks, JsonMap, MAX_CARD_BATCH, NewBoardView,
    NewCardAttachment, PAGE_ORDER_FIELD, RestoredCards, ViewType, default_blank_board_scaffolding,
    drop_attachments, is_id, new_id, place_view_at,
};
use fvoci_store::MovedCards;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization as _;

use super::blocks::{ChangeAction, log_notification};
use super::board_parts::{
    ATTACH_DENIED, CREATE_VIEW_DENIED, DUPLICATE_VIEW_DENIED, MOVE_VIEW_DENIED,
};
use super::changes::Changes;
use super::container_copies::titles_in;
use super::containers::refuse_named_id;
use super::language::Language;
use super::{App, ChangeNotification, Reached};
use crate::collab::Deletion;
use crate::error::{AppError, OrMissing};
use crate::permissions::ContainerPermission;

/// What who may not edit the board is refused copying a card with.
pub const DUPLICATE_CARD_DENIED: &str = "access denied to duplicate card";
/// What who may not edit the board is refused moving cards in a view with.
pub const MOVE_CARDS_DENIED: &str = "access denied to move cards";
/// What who may not edit the board is refused changing cards alike with.
pub const PATCH_CARDS_DENIED: &str = "access denied to patch cards";
/// What who may not edit the board is refused deleting cards in a batch with.
pub const DELETE_CARDS_DENIED: &str = "access denied to delete cards";
/// What who may not edit the board is refused bringing cards back in a batch with.
pub const RESTORE_CARDS_DENIED: &str = "access denied to restore cards";

impl App {
    /// Atomically duplicates `card_id` on the board `on` reached, for its editors,
    /// pre-copying referenced storage files under `loose_objects` marks first and then
    /// committing `files` records, cloned blocks (with remapped file IDs), and initial
    /// `body_versions` in a single database transaction.
    ///
    /// The card is found on the board before any of its documents is written: one of
    /// another board, or a block of another type, is not there, and nothing of it is
    /// touched. If copying any file in storage fails, all newly written objects are
    /// given up and an error is returned without committing any block rows.
    ///
    /// # Errors
    ///
    /// Returns [`DUPLICATE_CARD_DENIED`] as [`Reached::require`] does, 404 if the card is
    /// not a card of the board, 413 (`storage_full`) if copying files would exceed
    /// `max_org_storage_bytes`, and 500 if storage copy fails.
    pub async fn duplicate_card(
        &self,
        on: &Reached,
        card_id: &str,
        duplicate_as: DuplicateAs,
    ) -> Result<Card, AppError> {
        let container = on.require(ContainerPermission::ManageCards, DUPLICATE_CARD_DENIED)?;
        let (board_id, user_id) = (on.container_id(), on.user_id());
        // Before its documents, or those of the cards below it, are written.
        self.block_of_board(board_id, card_id, BlockType::Card)
            .await?;
        let mut sources = vec![card_id.to_owned()];
        sources.extend(
            self.blocks_below(card_id)
                .await?
                .into_iter()
                .filter(|child| {
                    child.container_id == board_id && child.block_type == BlockType::Card
                })
                .map(|child| child.id),
        );
        self.collab().write_bodies(self, &sources).await?;

        let prepared = self
            .store()
            .prepare_card_duplicate(board_id, card_id, duplicate_as)
            .await?;
        let file_ids: Vec<String> = prepared
            .source_files
            .iter()
            .map(|file| file.stored_name.clone())
            .collect();
        let (file_map, staged_files, written_places) = self
            .pre_copy_files_to_container(
                self,
                board_id,
                &prepared.org_id,
                board_id,
                &file_ids,
                user_id,
            )
            .await?;

        let mut blocks = prepared.blocks;
        if let Err(error) = remap_copied_block_files(&mut blocks, &file_map) {
            for place in written_places {
                place.give_up().await;
            }
            return Err(error);
        }

        let committed = {
            let _structure = self.collab().changing_structure(self, board_id).await;
            self.store()
                .commit_card_duplicate(board_id, card_id, blocks, &staged_files, user_id)
                .await
        };
        let stored = match committed {
            Ok(stored) => {
                for place in written_places {
                    place.settled_in_transaction();
                }
                stored
            }
            Err(error) => {
                for place in written_places {
                    place.give_up().await;
                }
                return Err(error.into());
            }
        };
        let root = stored
            .first()
            .ok_or_else(|| AppError::not_found("card"))?
            .clone();
        // The copy is stored: its members and the webhooks are told before the answer is
        // read back, which may still fail.
        self.tell(Changes::in_workspace(&container.workspace_id).changed(stored));
        self.card_of_block(&root).await
    }

    /// Atomically moves `1..=200` cards in `view_id` of the board `on` reached, for its
    /// editors, acquiring the `Collab` structure lock before the database
    /// `lock_container` lock and broadcasting the moved cards and the cards numbered
    /// anew to leave them room. Where the move gives cards a value that writes their
    /// body (it completes cards that advance their own due date, which unchecks the
    /// tasks of their bodies), it is written around those cards' documents instead
    /// ([`Collab::write_whole`](crate::collab::Collab::write_whole)), and their `readAt`
    /// moved past what this request wrote of what their editors typed.
    ///
    /// The cards are checked by the store under the board's lock
    /// (`Store::move_cards_in_view`): an identifier of a card of another board, one the
    /// caller may not read, and one of nothing are refused alike. They are read before
    /// only to find those written around their documents, which are none where one of
    /// them is not a card of the board. The cards as they were before, which tell which
    /// next cards completing them made, are read in the same transaction.
    ///
    /// # Errors
    ///
    /// Returns [`MOVE_CARDS_DENIED`] as [`Reached::require`] does, 400 for
    /// duplicate/out-of-range `cardIds`, a card that is not a live card of the board,
    /// invalid `groupPropertyId` / `groupValue`, a `readAt` of a card not moved, or
    /// invalid `afterCardId`, 404 if the view is absent, 409 if a card given its
    /// value changed since its `readAt`, and the errors of `Collab::write_whole`.
    pub async fn move_cards_in_view(
        &self,
        on: &Reached,
        view_id: &str,
        request: &CardMovesRequest,
        notification: ChangeNotification,
    ) -> Result<CardMovesResult, AppError> {
        let container = on.require(ContainerPermission::ManageCards, MOVE_CARDS_DENIED)?;
        let (board_id, user_id) = (on.container_id(), on.user_id());
        // Cards whose new value writes their body (a completion that unchecks its tasks)
        // are moved around their documents, as `patch_blocks` writes them.
        let read = self.cards_valued_whole(board_id, request).await;
        let whole = read
            .iter()
            .map(|block| (block.id.clone(), board_id.to_owned()))
            .collect();
        let (board, view, owned, user) = (
            board_id.to_owned(),
            view_id.to_owned(),
            request.clone(),
            user_id.to_owned(),
        );
        let MovedCards {
            before,
            updated,
            companions,
        } = self
            .write_blocks(vec![board_id.to_owned()], whole, async move |app| {
                let request = app.read_moves_past_body_writes(&read, owned).await?;
                Ok(app
                    .store_telling(notification)
                    .move_cards_in_view(&board, &view, &request, &user)
                    .await?)
            })
            .await?;
        let cards = self
            .cards_of_blocks(&updated.iter().collect::<Vec<_>>())
            .await?;
        let companion_cards = self
            .cards_of_blocks(&companions.iter().collect::<Vec<_>>())
            .await?;
        for block in updated.iter().chain(&companions) {
            log_notification(notification, ChangeAction::Update, &block.id);
        }
        // The next cards after the cards they follow.
        let made = super::blocks::cards_made_after(&before, &updated);
        self.tell(
            Changes::in_workspace(&container.workspace_id)
                .changed(updated.into_iter().chain(companions))
                .reread(made),
        );
        Ok(CardMovesResult {
            cards,
            companion_cards,
        })
    }

    /// The cards of the board `board_id` that `request` names and whose value it sets,
    /// where that writes their body whole ([`crate::collab::values_write_body_whole`]),
    /// as they are read now. A request that names something else than a card of the
    /// board, or more cards than a move takes ([`MAX_CARD_BATCH`]), names none: the
    /// store refuses it, under the board's lock, before reading what it names.
    async fn cards_valued_whole(&self, board_id: &str, request: &CardMovesRequest) -> Vec<Block> {
        let sets_value = request
            .group_property_id
            .as_deref()
            .is_some_and(|property_id| !property_id.is_empty());
        let ids = &request.card_ids;
        if !sets_value || ids.len() > MAX_CARD_BATCH || !ids.iter().all(|card_id| is_id(card_id)) {
            return Vec::new();
        }
        let Ok(blocks) = self.store().get_blocks_by_ids(&request.card_ids).await else {
            return Vec::new();
        };
        if blocks
            .iter()
            .any(|block| block.container_id != board_id || block.block_type != BlockType::Card)
        {
            return Vec::new();
        }
        blocks
            .into_iter()
            .filter(crate::collab::values_write_body_whole)
            .collect()
    }

    /// `request` with the `readAt` of each card of `read` moved past what was written of
    /// its body alone since it was read ([`App::read_past_body_writes`]).
    ///
    /// # Errors
    ///
    /// Returns a not-found error if one of the cards is gone.
    async fn read_moves_past_body_writes(
        &self,
        read: &[Block],
        mut request: CardMovesRequest,
    ) -> Result<CardMovesRequest, AppError> {
        for block in read {
            let Some(read_at) = request.read_at.get_mut(&block.id) else {
                continue;
            };
            let patch = fvoci_model::BlockPatch {
                read_at: Some(*read_at),
                ..fvoci_model::BlockPatch::default()
            };
            if let Some(past) = self.read_past_body_writes(block, patch).await?.read_at {
                *read_at = past;
            }
        }
        Ok(request)
    }

    /// Atomically deletes `1..=200` cards on the board `on` reached, for its editors, as
    /// individually restorable deletion families, acquiring the `Collab` container gate
    /// before the database lock. Only the documents of the board's own cards are written
    /// before it (`Deletion::Blocks`).
    ///
    /// # Errors
    ///
    /// Returns [`DELETE_CARDS_DENIED`] as [`Reached::require`] does, 400 for
    /// invalid/duplicate `card_ids` or non-card blocks, and 404 if any requested card is
    /// not on the board.
    pub async fn batch_delete_cards(
        &self,
        on: &Reached,
        card_ids: &[String],
        notification: ChangeNotification,
    ) -> Result<(), AppError> {
        let container = on.require(ContainerPermission::ManageCards, DELETE_CARDS_DENIED)?;
        let (board_id, user_id) = (on.container_id(), on.user_id());
        let owned_board = board_id.to_owned();
        let owned_ids = card_ids.to_vec();
        let owned_user = user_id.to_owned();
        let deleted = self
            .collab()
            .remove(
                self,
                Deletion::Blocks {
                    container_id: board_id.to_owned(),
                    block_ids: card_ids.to_vec(),
                },
                async move |app| {
                    Ok(app
                        .store_telling(notification)
                        .batch_delete_cards(&owned_board, &owned_ids, &owned_user)
                        .await?)
                },
            )
            .await?;
        for card_id in card_ids {
            log_notification(notification, ChangeAction::Delete, card_id);
        }
        let deleted_cards = deleted
            .into_iter()
            .filter(|block| block.block_type == BlockType::Card);
        self.tell(Changes::in_workspace(&container.workspace_id).deleted(deleted_cards));
        Ok(())
    }

    /// Changes the property values of the cards of `batch` on the board `on` reached
    /// alike, for its editors, all or none in one transaction, each as
    /// `App::patch_card` changes one: the values and what the board allows of them are
    /// checked alike, and whom a card is newly given to is told as `notification` says.
    /// Returns the cards as they are now, in the order of `batch`; listeners and
    /// webhooks are told in the background.
    ///
    /// # Errors
    ///
    /// Returns [`PATCH_CARDS_DENIED`] as [`Reached::require`] does, a not-found error for
    /// a card that is not on the board (also one of another board, or a block of another
    /// type), a bad request for a template of the board's cards, and the errors of
    /// `App::patch_blocks`.
    pub async fn patch_cards(
        &self,
        on: &Reached,
        batch: &CardBatchPatch,
        notification: ChangeNotification,
    ) -> Result<Vec<Card>, AppError> {
        let container = on.require(ContainerPermission::ManageCards, PATCH_CARDS_DENIED)?;
        let (board_id, user_id) = (on.container_id(), on.user_id());
        let cards = self.cards_of_board(board_id, &batch.card_ids).await?;
        if let Some(index) = cards.iter().position(Block::is_template) {
            return Err(AppError::bad_request(
                "a template of the board's cards is not patched in a batch",
            )
            .with_pointer(format!("/cardIds/{index}")));
        }
        let block_patches = batch
            .card_ids
            .iter()
            .map(|card_id| batch.card_patch(card_id).to_block_patch())
            .collect::<Result<Vec<_>, _>>()?;
        let alike = BlockPatchBatch {
            block_ids: batch.card_ids.clone(),
            block_patches,
        };
        self.patch_blocks(&container.workspace_id, &alike, user_id, notification)
            .await?;
        let blocks = self.cards_of_board(board_id, &batch.card_ids).await?;
        self.cards_of_blocks(&blocks.iter().collect::<Vec<_>>())
            .await
    }

    /// The cards of the board with these identifiers, in their order: one that is not
    /// there, of another board or a block of another type is not found, as the path
    /// names the board; so is text that is no identifier.
    async fn cards_of_board(
        &self,
        board_id: &str,
        card_ids: &[String],
    ) -> Result<Vec<Block>, AppError> {
        let not_found = || AppError::not_found("card");
        if !card_ids.iter().all(|card_id| is_id(card_id)) {
            return Err(not_found());
        }
        let blocks = self
            .store()
            .get_blocks_by_ids(card_ids)
            .await
            .or_missing("card")?;
        let mut by_id: HashMap<String, Block> = blocks
            .into_iter()
            .filter(|block| block.container_id == board_id && block.block_type == BlockType::Card)
            .map(|block| (block.id.clone(), block))
            .collect();
        card_ids
            .iter()
            .map(|card_id| by_id.remove(card_id).ok_or_else(not_found))
            .collect()
    }

    /// Atomically restores `1..=200` deleted cards on the board `on` reached, for its
    /// editors, acquiring the `Collab` structure lock before the database lock and
    /// returning the restored cards.
    ///
    /// # Errors
    ///
    /// Returns [`RESTORE_CARDS_DENIED`] as [`Reached::require`] does, 400 for
    /// invalid/duplicate `card_ids`, 404 if any requested card is not in the board's
    /// trash, and 409 if a card cannot be restored.
    pub async fn batch_restore_cards(
        &self,
        on: &Reached,
        card_ids: &[String],
    ) -> Result<RestoredCards, AppError> {
        let container = on.require(ContainerPermission::ManageCards, RESTORE_CARDS_DENIED)?;
        let (board_id, user_id) = (on.container_id(), on.user_id());
        let restored = {
            let _structure = self.collab().changing_structure(self, board_id).await;
            self.store()
                .batch_restore_cards(board_id, card_ids, user_id)
                .await?
        };
        let restored_cards: Vec<&Block> = restored
            .iter()
            .filter(|block| block.block_type == BlockType::Card)
            .collect();
        let cards = self.cards_of_blocks(&restored_cards).await?;
        for block in &restored_cards {
            log_notification(ChangeNotification::Send, ChangeAction::Add, &block.id);
        }

        let restored_cards = restored
            .into_iter()
            .filter(|block| block.block_type == BlockType::Card);
        self.tell(Changes::in_workspace(&container.workspace_id).changed(restored_cards));
        Ok(RestoredCards { cards })
    }

    /// Creates a fractional-indexed view on the board `on` reached, for its editors, as
    /// a view is changed, deleted and brought back ([`App::patch_view`]): who only
    /// manages the board is told that it is not there.
    ///
    /// # Errors
    ///
    /// Returns [`CREATE_VIEW_DENIED`] as [`Reached::require`] does, and 400 if `new` is
    /// invalid.
    pub async fn create_board_view(
        &self,
        on: &Reached,
        new: &NewBoardView,
    ) -> Result<BoardViewWrite, AppError> {
        let container = on.require(ContainerPermission::ManageCards, CREATE_VIEW_DENIED)?;
        let (board_id, user_id) = (on.container_id(), on.user_id());
        let write = {
            let _structure = self.collab().changing_structure(self, board_id).await;
            self.store()
                .create_board_view(board_id, new, user_id)
                .await?
        };
        self.tell(view_written(&container.workspace_id, &write));
        Ok(write)
    }

    /// Moves `view_id` on the board `on` reached using server-side fractional indexing,
    /// for its editors, as [`App::create_board_view`] makes one.
    ///
    /// # Errors
    ///
    /// Returns [`MOVE_VIEW_DENIED`] as [`Reached::require`] does, 404 if `view_id` does
    /// not exist and 400 if `mv.after` is invalid.
    pub async fn move_board_view(
        &self,
        on: &Reached,
        view_id: &str,
        mv: &BoardViewMove,
    ) -> Result<BoardViewWrite, AppError> {
        let container = on.require(ContainerPermission::ManageCards, MOVE_VIEW_DENIED)?;
        let (board_id, user_id) = (on.container_id(), on.user_id());
        let write = {
            let _structure = self.collab().changing_structure(self, board_id).await;
            self.store()
                .move_board_view(board_id, view_id, mv, user_id)
                .await?
        };
        self.tell(view_written(&container.workspace_id, &write));
        Ok(write)
    }

    /// Duplicates `view_id` on the board `on` reached using server-side fractional
    /// indexing, for its editors, as [`App::create_board_view`] makes one.
    ///
    /// # Errors
    ///
    /// Returns [`DUPLICATE_VIEW_DENIED`] as [`Reached::require`] does, 404 if `view_id`
    /// does not exist and 400 if `dup` is invalid.
    pub async fn duplicate_board_view(
        &self,
        on: &Reached,
        view_id: &str,
        dup: &BoardViewDuplicate,
        accept_language: Option<&str>,
    ) -> Result<BoardViewWrite, AppError> {
        let denial = DUPLICATE_VIEW_DENIED;
        let container = on.require(ContainerPermission::ManageCards, denial)?;
        let (board_id, user_id) = (on.container_id(), on.user_id());
        let language = self.language_for(user_id, accept_language).await?;
        let titles = titles_in(language, ContainerKind::Board);
        let write = {
            let _structure = self.collab().changing_structure(self, board_id).await;
            self.store()
                .duplicate_board_view(board_id, view_id, dup, titles.copy_of, user_id)
                .await?
        };
        self.tell(view_written(&container.workspace_id, &write));
        Ok(write)
    }

    /// Creates a verified attachment block on `card_id` of the board `on` reached, for
    /// its editors, after locking and verifying that `request.file_id` belongs to the
    /// board.
    ///
    /// # Errors
    ///
    /// Returns [`ATTACH_DENIED`] as [`Reached::require`] does, 404 if `card_id` is absent
    /// and 400 if `request.file_id` does not belong to the board.
    pub async fn create_card_attachment(
        &self,
        on: &Reached,
        card_id: &str,
        request: &NewCardAttachment,
        notification: ChangeNotification,
    ) -> Result<Block, AppError> {
        let container = on.require(ContainerPermission::ManageCards, ATTACH_DENIED)?;
        let (board_id, user_id) = (on.container_id(), on.user_id());
        let normalized = NewCardAttachment {
            file_id: request.file_id.clone(),
            title: request
                .title
                .as_deref()
                .map(|title| title.nfc().collect::<String>()),
        };
        let attachment = {
            let _structure = self.collab().changing_structure(self, board_id).await;
            self.store_telling(notification)
                .create_card_attachment(board_id, card_id, &normalized, user_id)
                .await?
        };
        log_notification(notification, ChangeAction::Add, &attachment.id);
        self.tell(Changes::in_workspace(&container.workspace_id).changed([attachment.clone()]));
        Ok(attachment)
    }
}

/// What a new board starts with besides what its request names.
#[derive(Debug, Clone, PartialEq)]
pub enum BoardStart {
    /// Nothing: no view, and the properties the request names.
    Empty,
    /// For a blank board that is no template, localized `status`/`assignee`/`due`
    /// properties and a first kanban view (`scaffold`); any other board is made as it is.
    Scaffolded,
    /// This first view (`firstView`).
    WithView(NewBoardView),
}

impl App {
    /// Creates a new board container with what `start` says: its first view, made with
    /// it in one transaction, or the default `status`/`assignee`/`due` properties,
    /// `done_when`, `due_date_property_id` and a first kanban view, or neither. The user
    /// becomes the board's admin.
    ///
    /// # Errors
    ///
    /// Returns a bad request naming `/id` for a board that names its identifier, as
    /// every way of making a board does, one naming `/firstView` for a first view that is
    /// refused, and
    /// the errors of [`App::create_container_with_admin`] or
    /// [`App::create_containers_and_blocks_with_admin`].
    pub async fn create_board(
        &self,
        mut container: Container,
        start: BoardStart,
        user_id: &str,
        accept_language: Option<&str>,
    ) -> Result<Container, AppError> {
        refuse_named_id(&container)?;
        let view = match start {
            BoardStart::Empty => None,
            BoardStart::Scaffolded
                if container.is_template || !container.card_properties.is_empty() =>
            {
                None
            }
            BoardStart::Scaffolded => {
                let language = self.language_for(user_id, accept_language).await?;
                let locale = if language == Language::Korean {
                    BoardLocale::Korean
                } else {
                    BoardLocale::English
                };
                let scaffold = default_blank_board_scaffolding(locale);
                if container.due_date_property_id.is_none() {
                    container.due_date_property_id = Some(scaffold.due.id.clone());
                }
                if container.done_when.is_none() {
                    container.done_when = Some(scaffold.done_when.clone());
                }
                container.card_properties = scaffold.properties();
                container.id = new_id();
                Some(first_view_of_scaffold(&container.id, &scaffold, locale))
            }
            BoardStart::WithView(new) => {
                container.id = new_id();
                let view = first_view(&container.id, new);
                view.validate()
                    .map_err(|refused| AppError::from(refused).under(FIRST_VIEW))?;
                Some(view)
            }
        };
        let Some(view) = view else {
            return self.create_container_with_admin(container, user_id).await;
        };
        let view_id = view.id.clone();
        // The board and its first view are one transaction: no board is left without it.
        let made = self
            .create_containers_and_blocks_with_admin(
                ContainersAndBlocks {
                    containers: vec![container],
                    blocks: vec![view],
                },
                user_id,
            )
            .await
            .map_err(|error| error.of_block(&view_id, FIRST_VIEW))?;
        made.containers
            .into_iter()
            .next()
            .ok_or_else(|| AppError::internal("the board was not made"))
    }
}

/// What a write of a view changed: the views numbered anew for it, then the view.
fn view_written(workspace_id: &str, write: &BoardViewWrite) -> Changes {
    let told = write.companion_views.iter().chain([&write.view]).cloned();
    Changes::in_workspace(workspace_id).changed(told)
}

/// The JSON Pointer to the first view of a board in the request that makes the board.
const FIRST_VIEW: &str = "/firstView";

/// The first view of the board `board_id` as `new` asks for it, first among its views:
/// as `createBoardView` makes a view.
fn first_view(board_id: &str, new: NewBoardView) -> Block {
    let (order, _) = place_view_at(&[], 0);
    let mut fields = new.fields.unwrap_or_default();
    fields.insert(
        "viewType".to_owned(),
        Value::String(new.view_type.as_str().to_owned()),
    );
    fields.insert(PAGE_ORDER_FIELD.to_owned(), Value::String(order));
    Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::View,
        title: new.title,
        fields,
        ..Block::default()
    }
}

/// The first view of a scaffolded board `board_id`: a kanban grouped by its status, of
/// the cards that have one, showing who each is given to and when it is due. Its title
/// is the one the web app gives the first view of a board it makes.
fn first_view_of_scaffold(
    board_id: &str,
    scaffold: &BlankBoardScaffolding,
    locale: BoardLocale,
) -> Block {
    let visible_groups: Vec<&str> = scaffold
        .status
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    let (order, _) = place_view_at(&[], 0);
    let mut fields = JsonMap::new();
    fields.insert(
        "viewType".to_owned(),
        Value::String(ViewType::Board.as_str().to_owned()),
    );
    fields.insert(
        "groupBy".to_owned(),
        Value::String(scaffold.status.id.clone()),
    );
    fields.insert("visibleGroups".to_owned(), json!(visible_groups));
    fields.insert("hiddenGroups".to_owned(), json!([""]));
    fields.insert(
        "shownProperties".to_owned(),
        json!([scaffold.assignee.id, scaffold.due.id]),
    );
    fields.insert(PAGE_ORDER_FIELD.to_owned(), Value::String(order));
    Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::View,
        title: match locale {
            BoardLocale::Korean => "보드 뷰",
            BoardLocale::English => "Board view",
        }
        .to_owned(),
        fields,
        ..Block::default()
    }
}

/// Gives copied `blocks` the files their copies were written to (`file_map`, from the
/// stored name of the original to that of the copy). An attachment whose file was not
/// copied goes, and out of the `contentOrder` of the block that lists it: a copy never
/// names a file of the card it was made from, nor an empty one.
///
/// # Errors
///
/// Returns a bad request if a body grows past its size limit.
pub(super) fn remap_copied_block_files(
    blocks: &mut Vec<Block>,
    file_map: &HashMap<String, String>,
) -> Result<(), AppError> {
    drop_attachments(blocks, |file| {
        file.is_none_or(|file| file_map.contains_key(file))
    });
    for block in blocks.iter_mut() {
        if block
            .body
            .as_ref()
            .is_some_and(|body| !body.file_ids().is_empty())
        {
            block.body = block
                .body
                .take()
                .and_then(|body| body.with_files_renamed(|old| file_map.get(old).cloned()));
            if let Some(body) = &block.body {
                body.check_size()
                    .map_err(|error| AppError::from_body_error("body", error))?;
            }
        }
        if let Some(new_name) = block
            .attachment_file()
            .and_then(|old| file_map.get(old))
            .cloned()
        {
            block
                .fields
                .insert("fileId".to_owned(), Value::String(new_name));
            block.fields.remove("attachmentId");
        }
    }
    Ok(())
}
