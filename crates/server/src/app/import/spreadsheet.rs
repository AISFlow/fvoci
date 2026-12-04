//! A spreadsheet (`.csv`, `.tsv` or `.xlsx`) imported as the cards of a board: read and
//! its columns inferred for a preview that stores nothing, then made into a new board
//! with a table and a kanban view, or added to a board that is there, each in one
//! transaction.
//!
//! An import takes one of the user's import places ([`App::start_import`]), as an
//! archive's does, and holds it until its cards are stored, also on the blocking thread
//! a request that goes away leaves running. The file is read, its rows made into cards
//! and the cards planned against a board's properties there ([`read::read_grid`],
//! [`columns::map_rows`], [`fvoci_model::plan_cards`]), before the board's structure is
//! guarded; a board that is there is held only to check its properties are still those
//! planned against and to write ([`fvoci_store::Store::append_planned_cards`]), and the
//! cards are written all at once.

mod columns;
mod read;
#[cfg(test)]
mod tests;

use fvoci_model::{
    Block, BlockType, CardPropertyDefinition, CardsPlan, Container, ContainerKind,
    ContainerVisibility, ContainersAndBlocks, ImportColumn, JsonMap, NewOptions, PAGE_ORDER_FIELD,
    PropertyType, SpreadsheetBoardImported, SpreadsheetCards, SpreadsheetCardsImported,
    SpreadsheetImportOptions, SpreadsheetPlanError, SpreadsheetPreview, SpreadsheetWarnings,
    new_id, plan_cards, spread_view_orders,
};
use fvoci_store::{PlannedAppend, SpreadsheetAppend};
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization as _;

use super::super::language::Language;
use super::super::{App, Changes, Reached, Slot};
use crate::error::{AppError, Reason};
use crate::permissions::ContainerPermission;
use columns::{Destination, MappedRows, map_rows, preview_of};
use read::{Grid, file_stem, read_grid};

/// What a caller who may not add cards to the board is told.
pub const IMPORT_SPREADSHEET_DENIED: &str = "access denied to import a spreadsheet into the board";

/// What a caller who may not change the board's properties is told when the import would
/// add one.
pub const IMPORT_PROPERTIES_DENIED: &str =
    "access denied to add properties to the board from a spreadsheet";

/// A spreadsheet file as it was sent.
#[derive(Debug, Clone)]
pub struct SpreadsheetUpload {
    /// The file's name as the form gave it.
    pub file_name: String,
    /// The file.
    pub bytes: Vec<u8>,
}

/// Runs `work` on a blocking thread.
async fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        AppError::internal(format_args!("spreadsheet import worker failed: {error}"))
    })?
}

/// Runs `work` on a blocking thread that holds `slot`, an import's place, until the work
/// ends, also where the request goes away meanwhile; gives the place back with what the
/// work made, and lets it go with the work where it fails.
async fn off_thread_holding<T: Send + 'static>(
    slot: Slot,
    work: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<(T, Slot), AppError> {
    off_thread(move || work().map(|made| (made, slot))).await
}

/// The board a spreadsheet's cards go to, or why not: refused (403) or not found unless
/// it is a board of cards the caller may add cards to.
///
/// # Errors
///
/// As the summary says.
pub fn require_spreadsheet_board(on: &Reached) -> Result<&Container, AppError> {
    let board = on.require(ContainerPermission::ManageCards, IMPORT_SPREADSHEET_DENIED)?;
    if board.kind != ContainerKind::Board {
        return Err(AppError::not_found("board"));
    }
    Ok(board)
}

impl App {
    /// The preview of a spreadsheet: its sheets, the header and first rows of the sheet
    /// `sheet` (or of the first with cells), what each column is inferred as, and how
    /// many rows it has. Nothing is stored. For a board that is there (`on`), the caller
    /// is one who may add cards to it; else the caller makes boards in the workspace,
    /// which the route checks.
    ///
    /// # Errors
    ///
    /// Returns 403 or 404 for a board the caller may not add cards to, and 422 for a file
    /// that is no spreadsheet the server reads, cannot be read, is past a bound, or has
    /// no sheet of the name.
    pub async fn preview_spreadsheet(
        &self,
        on: Option<&Reached>,
        upload: SpreadsheetUpload,
        sheet: Option<String>,
    ) -> Result<SpreadsheetPreview, AppError> {
        if let Some(on) = on {
            require_spreadsheet_board(on)?;
        }
        off_thread(move || {
            let grid = read_grid(&upload.file_name, &upload.bytes, sheet.as_deref())?;
            Ok(preview_of(grid, upload.file_name.nfc().collect()))
        })
        .await
    }

    /// Makes a board of a spreadsheet's rows in the workspace `workspace_id`, in one
    /// transaction: its properties as `options` maps the sheet's columns, a card for
    /// each row with something in it, a table view, and, where a property is a
    /// `select`, a kanban view grouped by the first. The caller, who makes boards in the
    /// workspace as the route checks, becomes its admin. The import takes one of the
    /// user's import places until the board is stored.
    ///
    /// # Errors
    ///
    /// Returns 429 where the user or the server runs as many imports as it may, 400 for a
    /// mapping that is no mapping of the sheet's columns, 422 as
    /// [`App::preview_spreadsheet`] says and for rows whose cards would hold more than
    /// [`fvoci_model::SPREADSHEET_MAX_CARD_BYTES`], and the errors of
    /// [`App::create_containers_and_blocks_with_admin`].
    pub async fn import_spreadsheet_board(
        &self,
        workspace_id: &str,
        user_id: &str,
        upload: SpreadsheetUpload,
        options: SpreadsheetImportOptions,
        accept_language: Option<&str>,
    ) -> Result<SpreadsheetBoardImported, AppError> {
        let slot = self.start_import(user_id)?;
        let language = self.language_for(user_id, accept_language).await?;
        let workspace = workspace_id.to_owned();
        let (made, _slot) = off_thread_holding(slot, move || {
            let SpreadsheetImportOptions {
                board_title,
                sheet,
                columns,
            } = options;
            let grid = read_grid(&upload.file_name, &upload.bytes, sheet.as_deref())?;
            let title = board_title_of(board_title.as_deref(), &upload.file_name, &grid);
            let mapped = map_rows(grid, &columns, Destination::NewBoard)?;
            new_board(workspace, title, mapped, language)
        })
        .await?;
        let NewBoard {
            made,
            cards,
            skipped_empty_rows,
            warnings,
        } = made;
        let view_id = made
            .blocks
            .first()
            .map_or_else(String::new, |view| view.id.clone());
        let created = self.create_with_new_cards(made, cards, user_id).await?;
        let board = created
            .containers
            .into_iter()
            .next()
            .ok_or_else(|| AppError::internal("the board was not made"))?;
        let created_card_ids: Vec<String> = created
            .blocks
            .into_iter()
            .filter(|block| block.block_type == BlockType::Card)
            .map(|card| card.id)
            .collect();
        tracing::debug!(board_id = %board.id, user_id, cards = created_card_ids.len(), "ImportSpreadsheetBoard");
        Ok(SpreadsheetBoardImported {
            board_id: board.id.clone(),
            view_id,
            board,
            imported_count: u32::try_from(created_card_ids.len()).unwrap_or(u32::MAX),
            created_card_ids,
            skipped_empty_rows,
            warnings: warnings.into_list(),
        })
    }

    /// Adds a card for each row of a spreadsheet with something in it to the board `on`
    /// reaches, after its last, in one transaction with the properties `options` maps
    /// columns to that it lacks and the options rows name that its `select` and
    /// `multiSelect` properties lack. The import takes one of the user's import places
    /// until the cards are stored.
    ///
    /// The caller is one who may add cards to the board; one who adds properties, one who
    /// may change them too. Where the caller may not change the properties, a property
    /// of choices gets no options, and a value naming one it lacks is left out with a
    /// warning.
    ///
    /// # Errors
    ///
    /// Returns 403 or 404 for a board the caller may not add cards to, 429 where the user
    /// or the server runs as many imports as it may, 403 for one whose properties they
    /// may not change when the mapping adds one, 400 for a mapping that is no mapping of
    /// the sheet's columns onto the board, 409 for a property mapped to that the board
    /// has no more or is of a type that takes no values from a spreadsheet now, and 422
    /// as [`App::import_spreadsheet_board`] says.
    pub async fn import_spreadsheet_cards(
        &self,
        on: &Reached,
        upload: SpreadsheetUpload,
        options: SpreadsheetImportOptions,
    ) -> Result<SpreadsheetCardsImported, AppError> {
        let board = require_spreadsheet_board(on)?.clone();
        let slot = self.start_import(on.user_id())?;
        let properties = board.card_properties.clone();
        let (mapped, slot) = off_thread_holding(slot, move || {
            let grid = read_grid(&upload.file_name, &upload.bytes, options.sheet.as_deref())?;
            map_rows(grid, &options.columns, Destination::Board(&properties))
        })
        .await?;
        let MappedRows {
            cards,
            skipped_empty_rows,
            mut warnings,
        } = mapped;
        // Planned before the board's structure is guarded: a writer of the board that
        // waits for the guard does not wait for the plan too.
        let new_options = new_options_for(on, &cards.columns)?;
        let first =
            Planned::of(&board.id, &board.card_properties, &cards, new_options, slot).await?;
        let appended = {
            let _structure = self.collab().changing_structure(self, &board.id).await;
            // What the caller may do now, read again just before the write: a grant taken
            // away while the sheet was read adds no cards, properties or options.
            let now = self.reach(on.user_id(), &board.id).await?;
            let held = require_spreadsheet_board(&now)?;
            let new_options = new_options_for(&now, &cards.columns)?;
            self.append_planned(&held.id, &cards, first, new_options, on.user_id())
                .await?
        };
        warnings.extend(appended.warnings);
        let mut changes = Changes::in_workspace(&board.workspace_id);
        if appended.properties_changed {
            changes = changes.made([appended.board.clone()], []);
        }
        let created_card_ids: Vec<String> =
            appended.cards.iter().map(|card| card.id.clone()).collect();
        self.tell_now(changes.changed(appended.cards).changed(appended.renumbered))
            .await;
        tracing::debug!(board_id = %board.id, user_id = on.user_id(), cards = created_card_ids.len(), "ImportSpreadsheetCards");
        Ok(SpreadsheetCardsImported {
            board_id: board.id,
            board: appended.board,
            imported_count: u32::try_from(created_card_ids.len()).unwrap_or(u32::MAX),
            created_card_ids,
            added_property_ids: appended.added_property_ids,
            skipped_empty_rows,
            warnings: warnings.into_list(),
        })
    }
}

/// How many times the write may find the board's properties changed since the rows were
/// planned before the import is refused: the second time, the rows were planned again
/// against the properties the first found.
const PROPERTY_CHANGES: usize = 2;

/// Rows planned as cards against a board's properties, and the import's place, held
/// while they were.
struct Planned {
    /// The properties the rows were planned against.
    against: Vec<CardPropertyDefinition>,
    /// Whether the plan adds options.
    new_options: NewOptions,
    plan: CardsPlan,
    slot: Slot,
}

impl Planned {
    /// Plans `cards` against `against`, the properties of the board `board_id`, on a
    /// blocking thread that holds `slot`.
    ///
    /// # Errors
    ///
    /// What [`plan_refusal`] answers.
    async fn of(
        board_id: &str,
        against: &[CardPropertyDefinition],
        cards: &SpreadsheetCards,
        new_options: NewOptions,
        slot: Slot,
    ) -> Result<Self, AppError> {
        let (board_id, properties, rows) = (board_id.to_owned(), against.to_vec(), cards.clone());
        let (plan, slot) = off_thread_holding(slot, move || {
            plan_cards(&board_id, &properties, rows, new_options).map_err(plan_refusal)
        })
        .await?;
        Ok(Self {
            against: against.to_vec(),
            new_options,
            plan,
            slot,
        })
    }
}

impl App {
    /// Adds the cards of `planned` to the board `board_id`, where its properties are still
    /// those it was planned against and it adds options as `new_options` says now; plans
    /// `cards` again, on a blocking thread, against the properties the write found where
    /// they changed in between, until [`PROPERTY_CHANGES`] changes are found, and as
    /// `new_options` says where the caller's grant changed since the plan.
    ///
    /// # Errors
    ///
    /// Returns 409 for properties that kept changing, and what [`plan_refusal`] and
    /// storing answer.
    async fn append_planned(
        &self,
        board_id: &str,
        cards: &SpreadsheetCards,
        planned: Planned,
        new_options: NewOptions,
        user_id: &str,
    ) -> Result<SpreadsheetAppend, AppError> {
        let mut planned = planned;
        if planned.new_options != new_options {
            planned =
                Planned::of(board_id, &planned.against, cards, new_options, planned.slot).await?;
        }
        let mut changes = 0;
        loop {
            let Planned {
                against,
                plan,
                slot,
                ..
            } = planned;
            let now = match self
                .store()
                .append_planned_cards(board_id, &against, plan, user_id)
                .await?
            {
                PlannedAppend::Stored(appended) => return Ok(*appended),
                PlannedAppend::Changed(now) => now,
            };
            changes += 1;
            if changes >= PROPERTY_CHANGES {
                return Err(AppError::conflict(
                    "the board's properties changed while the rows were planned: import again",
                ));
            }
            planned = Planned::of(board_id, &now, cards, new_options, slot).await?;
        }
    }
}

/// Whether the rows give the board's properties of choices the options they lack: so for
/// one who may change its properties (`on`'s grant), not for another.
///
/// # Errors
///
/// Returns 403 where `columns` add a property, for one who may not change them.
fn new_options_for(on: &Reached, columns: &[ImportColumn]) -> Result<NewOptions, AppError> {
    let may_change_properties = on.grant().allows(ContainerPermission::ManageProperties);
    let adds_properties = columns
        .iter()
        .any(|column| matches!(column, ImportColumn::New { .. }));
    if adds_properties && !may_change_properties {
        return Err(on.refusal(IMPORT_PROPERTIES_DENIED));
    }
    Ok(if may_change_properties {
        NewOptions::Added
    } else {
        NewOptions::Refused
    })
}

/// What the client is told of rows that make no cards on the board as it is held.
fn plan_refusal(refused: SpreadsheetPlanError) -> AppError {
    match refused {
        SpreadsheetPlanError::PropertyGone { .. } | SpreadsheetPlanError::NotImportable { .. } => {
            AppError::conflict(format_args!("{refused}: preview the spreadsheet again"))
        }
        SpreadsheetPlanError::InvalidCard { .. } | SpreadsheetPlanError::InvalidValue { .. } => {
            AppError::bad_request(refused)
        }
        SpreadsheetPlanError::TooLarge { .. } => AppError::unprocessable_entity(format_args!(
            "{refused}: import fewer rows or columns at a time"
        ))
        .with_reason(Reason::SpreadsheetTooLarge),
    }
}

/// The title of a board made of a spreadsheet: the one asked for, else the file's name
/// without its extension, else the sheet's name.
fn board_title_of(asked: Option<&str>, file_name: &str, grid: &Grid) -> String {
    let asked: String = asked.unwrap_or_default().nfc().collect();
    let title = [
        asked.trim().to_owned(),
        file_stem(file_name),
        grid.selected_sheet.clone(),
    ]
    .into_iter()
    .find(|title| !title.is_empty())
    .unwrap_or_default();
    title
        .chars()
        .take(fvoci_model::BLOCK_TITLE_MAX_CHARS)
        .collect()
}

/// A board made of a spreadsheet, before it is stored.
struct NewBoard {
    /// The board and its views.
    made: ContainersAndBlocks,
    /// Its cards, in the order of the rows, without places: they are placed as they are
    /// stored.
    cards: Vec<Block>,
    skipped_empty_rows: u32,
    warnings: SpreadsheetWarnings,
}

/// The board, its views and its cards, made of `mapped`.
fn new_board(
    workspace_id: String,
    title: String,
    mapped: MappedRows,
    language: Language,
) -> Result<NewBoard, AppError> {
    let MappedRows {
        cards,
        skipped_empty_rows,
        mut warnings,
    } = mapped;
    let board_id = new_id();
    let plan = plan_cards(&board_id, &[], cards, NewOptions::Added).map_err(plan_refusal)?;
    warnings.extend(plan.warnings);
    let board = Container {
        id: board_id,
        workspace_id,
        visibility: ContainerVisibility::Private,
        kind: ContainerKind::Board,
        title,
        card_properties: plan.card_properties,
        ..Container::default()
    };
    board.validate().map_err(AppError::bad_request)?;
    let views = views_of(&board, language);
    Ok(NewBoard {
        made: ContainersAndBlocks {
            containers: vec![board],
            blocks: views,
        },
        cards: plan.cards,
        skipped_empty_rows,
        warnings,
    })
}

/// The views of a board made of a spreadsheet: a table of every property, and, where a
/// property is a `select`, a kanban grouped by the first, of the others.
fn views_of(board: &Container, language: Language) -> Vec<Block> {
    let korean = language == Language::Korean;
    let all: Vec<&str> = board
        .card_properties
        .iter()
        .map(|def| def.id.as_str())
        .collect();
    let mut views = vec![view_block(
        &board.id,
        if korean { "표" } else { "Table" },
        json!({
            "viewType": "table",
            "visibleGroups": [],
            "hiddenGroups": [],
            "collapsedGroups": [],
            "shownProperties": all,
        }),
    )];
    let first_select = board
        .card_properties
        .iter()
        .find(|def| def.property_type == PropertyType::Select);
    if let Some(group) = first_select {
        let groups: Vec<&str> = group
            .options
            .iter()
            .map(|option| option.id.as_str())
            .collect();
        let shown: Vec<&str> = all.iter().copied().filter(|id| *id != group.id).collect();
        views.push(view_block(
            &board.id,
            if korean { "보드" } else { "Board" },
            json!({
                "viewType": "board",
                "groupBy": group.id,
                "visibleGroups": groups,
                "hiddenGroups": [""],
                "collapsedGroups": [],
                "shownProperties": shown,
            }),
        ));
    }
    let orders = spread_view_orders(views.len());
    for (view, order) in views.iter_mut().zip(orders) {
        view.fields
            .insert(PAGE_ORDER_FIELD.to_owned(), Value::String(order));
    }
    views
}

fn view_block(board_id: &str, title: &str, fields: Value) -> Block {
    let fields = match fields {
        Value::Object(map) => map,
        _ => JsonMap::new(),
    };
    Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::View,
        title: title.to_owned(),
        fields,
        ..Block::default()
    }
}
