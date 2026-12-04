//! The request bodies whose shape differs from what the server answers.
//!
//! The server decodes most bodies into the type it also answers with: a member that is
//! left out is taken as empty, and members the server sets itself are read and thrown
//! away. The contract says less and means it: these types list the members a request is
//! for, and which of them it needs. Nothing is decoded into them. A member that is
//! optional here may be left out; it may be `null` only where its schema says so (a
//! card's `body`, `regenerate`, a `displayName` or a setting to change).

#![expect(
    dead_code,
    reason = "these types describe request bodies; nothing is decoded into them"
)]

use fvoci_model::{
    BlockType, Body, CardOpen, CardPropertyDefinition, CategoryType, ContainerRole,
    ContainerVisibility, Credential, Density, DoneWhen, FormField, HourCycle, JsonMap, MinimumRole,
    NameShown, NewBoardView, RandomAssignment, Theme, Title, WeekStart,
};
use utoipa::ToSchema;

/// The identifiers of the users asked for: at least one, at most
/// [`MAX_USER_IDS`](crate::api::MAX_USER_IDS).
#[derive(Debug)]
pub(crate) struct UserIds;

impl utoipa::PartialSchema for UserIds {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        utoipa::openapi::schema::ArrayBuilder::new()
            .items(String::schema())
            .min_items(Some(1))
            .max_items(Some(crate::api::MAX_USER_IDS))
            .description(Some(
                "The identifiers of the users asked for: at least one, at most 200.",
            ))
            .into()
    }
}

impl ToSchema for UserIds {}

/// The identifiers the references of a body name: at most
/// [`MAX_REFERENCE_IDS`](crate::app::MAX_REFERENCE_IDS).
#[derive(Debug)]
pub(crate) struct ReferenceIds;

impl utoipa::PartialSchema for ReferenceIds {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        utoipa::openapi::schema::ArrayBuilder::new()
            .items(String::schema())
            .max_items(Some(crate::app::MAX_REFERENCE_IDS))
            .description(Some(format!(
                "The identifiers the references name, each the `id` of a node `reference`: \
                 at most {}.",
                crate::app::MAX_REFERENCE_IDS
            )))
            .into()
    }
}

impl ToSchema for ReferenceIds {}

/// A board to make.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct NewBoard {
    /// Whether the board is open or private.
    visibility: ContainerVisibility,
    /// The role a user gets who joins the board. Left out, `editor`.
    #[schema(nullable = false)]
    minimum_role: Option<MinimumRole>,
    /// The board's title.
    #[schema(nullable = false)]
    title: Option<String>,
    /// The board's description.
    #[schema(nullable = false)]
    description: Option<String>,
    /// The board's icon, usually one emoji.
    #[schema(nullable = false)]
    icon: Option<String>,
    /// Whether the description is shown in the interface.
    #[schema(nullable = false)]
    show_description: Option<bool>,
    /// Whether the board is a template.
    #[schema(nullable = false)]
    is_template: Option<bool>,
    /// The version of the built-in template the board came from.
    #[schema(nullable = false)]
    template_version: Option<i64>,
    /// Free-form properties of the board itself.
    #[schema(value_type = Option<Object>, nullable = false)]
    properties: Option<JsonMap>,
    /// The property definitions of the board's cards, in display order. Each needs a
    /// non-empty `id` that no other has.
    #[schema(nullable = false)]
    card_properties: Option<Vec<CardPropertyDefinition>>,
    /// Explicit card `date` property identifier driving `'Today'` and `due_soon` alerts.
    due_date_property_id: Option<String>,
    /// Rule defining when a card on the board counts as completed (`done`).
    done_when: Option<DoneWhen>,
    /// When `true` on a blank non-template board, populates default status, assignee, and
    /// due-date properties, `doneWhen`, and an initial Kanban view.
    #[schema(nullable = false)]
    scaffold: Option<bool>,
    /// The board's first view, made with it in one transaction. It goes after no other
    /// view: an `after` that names one is 400. Not with `scaffold`.
    #[schema(nullable = false)]
    first_view: Option<NewBoardView>,
}

/// A card to make.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct NewCard {
    /// The board of the path, if it is there at all.
    #[schema(nullable = false)]
    board_id: Option<String>,
    /// The identifier of the parent card on the same board; left out, empty, or `null`
    /// for a top-level card (depth 1). At most three levels deep; templates cannot have a
    /// parent or sub-cards.
    parent_id: Option<String>,
    /// The display title.
    #[schema(nullable = false)]
    title: Option<String>,
    /// The card's icon; at most one grapheme.
    #[schema(nullable = false)]
    icon: Option<String>,
    /// Whether the card is a template.
    #[schema(nullable = false)]
    is_template: Option<bool>,
    /// Property values by property identifier: a string, a list of strings, a date value,
    /// a list of relation link objects (`{"card", "kind", "lagDays"}`), or `null`.
    #[schema(value_type = Option<Object>, nullable = false)]
    properties: Option<JsonMap>,
    /// The card's body; left out or `null` for none.
    body: Option<Body>,
    /// The card's body in Markdown, as `Card.bodyMarkdown` says, in place of `body`.
    #[schema(nullable = false)]
    body_markdown: Option<String>,
    /// How the card repeats, as `Card.recurrence` says; left out for a card that does
    /// not.
    #[schema(nullable = false)]
    recurrence: Option<fvoci_model::Recurrence>,
}

/// A sidebar category to make.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct NewCategory {
    /// The display name; not blank.
    name: String,
    /// The user of the session: a user makes categories for themselves only.
    user_id: String,
    /// The workspace of the path.
    workspace_id: String,
    /// Whether the category is collapsed in the sidebar.
    #[schema(nullable = false)]
    collapsed: Option<bool>,
    /// The position of the category among the user's categories. It is stored 10
    /// higher: see `createCategory`.
    #[schema(nullable = false)]
    sort_order: Option<i64>,
    /// Left out, `custom`. A category that is made as `system` can be neither renamed
    /// nor deleted afterwards.
    #[schema(rename = "type")]
    #[schema(nullable = false)]
    category_type: Option<CategoryType>,
}

/// What a sidebar category is changed to. The name and the collapsed state are what
/// changes; a system category keeps its name.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct CategoryUpdate {
    /// The category of the path.
    id: String,
    /// The display name; not blank.
    name: String,
    /// The user of the session.
    user_id: String,
    /// The workspace of the path.
    workspace_id: String,
    /// Whether the category is collapsed in the sidebar. Left out, it is not.
    #[schema(nullable = false)]
    collapsed: Option<bool>,
}

/// A user to make a member of a board, and the role to give them.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct NewMember {
    /// The identifier of the user, who must be able to see the board's workspace.
    user_id: String,
    /// The role the user is to have on the board. Required when who asks manages the
    /// board's roles (`admin` included); on an open board an editor who does not manage
    /// roles grants the board's `minimumRole` (and asking for `admin` is 403).
    #[schema(nullable = false)]
    role: Option<ContainerRole>,
}

/// Whether a container's public link is to be enabled.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct PublicLinkRequest {
    /// `true` enables the public link, `false` turns it off. The read token a container
    /// had stops working when the link is turned off.
    enabled: bool,
    /// With `enabled`, `true` gives the container a new read token; the old one stops
    /// working.
    regenerate: Option<bool>,
}

/// An intake form to make: its title, and what else it is to be other than empty.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct NewBoardForm {
    /// The form's title, at most 200 characters.
    title: String,
    /// What the form says below its title, at most 4000 characters.
    description: Option<String>,
    /// Whether the form takes cards; `true` if left out.
    enabled: Option<bool>,
    /// The words of its button; the client's own if empty.
    submit_label: Option<String>,
    /// What it says once a card is taken; the client's own if empty.
    thank_you_message: Option<String>,
    /// The label of the card's title; the client's own if empty.
    title_field_label: Option<String>,
    /// Its questions, in order: at most 50.
    fields: Option<Vec<FormField>>,
    /// The values it sets on every card unasked, by property, as a card's `properties`.
    #[schema(value_type = Option<Object>)]
    default_properties: Option<JsonMap>,
    /// Whether a card is taken only with consent.
    consent_required: Option<bool>,
    /// The words consent is asked in: required with `consentRequired`.
    consent_text: Option<String>,
    /// The option of a `select` property drawn for each card.
    random_assignment: Option<RandomAssignment>,
}

/// A subscription to make.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct NewSubscription {
    /// The type of the block subscribed to.
    block_type: BlockType,
    /// The identifier of the block subscribed to.
    block_id: String,
    /// The user of the session: a user subscribes for themselves only.
    user_id: String,
}

/// Whether a user is to be an administrator of the instance.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct AdminChange {
    /// `true` makes the user an administrator, `false` ends that.
    is_admin: bool,
}

/// What a user changes of their handle and name. A member that is left out stays as it
/// is.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct AccountChange {
    /// The handle others @mention the user by: not blank, at most 64 characters, without
    /// `@`, control characters and characters that show nothing, break a line or turn the
    /// text around; white space around it is dropped. Not `null`.
    #[schema(min_length = 1, max_length = 64, nullable = false)]
    username: Option<String>,
    /// The given name, in the letters the person writes it in: at most 64 UTF-16 code
    /// units without control characters. Empty or `null` for none.
    first_name: Option<String>,
    /// The family name, in the letters the person writes it in; as `firstName`.
    last_name: Option<String>,
    /// The given name in Latin letters; as `firstName`.
    latin_first_name: Option<String>,
    /// The family name in Latin letters; as `firstName`.
    latin_last_name: Option<String>,
    /// The name the person wrote to be shown by; as `firstName`.
    custom_name: Option<String>,
    /// Which name the person is shown by; `null` leaves it as it is.
    name_shown: Option<NameShown>,
    /// The title written before the name; `null` for none.
    title: Option<Title>,
    /// The degrees and qualifications written after the name: at most three, each once,
    /// in the order they are written. `null` or empty for none.
    #[schema(max_items = 3)]
    credentials: Option<Vec<Credential>>,
}

/// The settings to change. A member that is left out stays as it is; one that is `null`
/// goes back to its default.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct SettingsChange {
    /// `auto`, for the time zone of the device, or the IANA name of a time zone, such
    /// as `Asia/Seoul`.
    time_zone: Option<String>,
    /// The day a week starts on.
    week_start: Option<WeekStart>,
    /// How the hours of a day are written.
    hour_cycle: Option<HourCycle>,
    /// The colors of the interface.
    theme: Option<Theme>,
    /// Where a card opens.
    card_open: Option<CardOpen>,
    /// How much room the interface gives each thing.
    density: Option<Density>,
    /// Whether a device that can do so answers touches with a vibration.
    haptics: Option<bool>,
    /// `auto`, for the language of the browser, or a language tag such as `ko` or
    /// `en-US`, in the shape the browsers' `Intl` reads (Unicode BCP 47), at most 64
    /// characters; the server keeps no list of languages, and keeps a tag as given.
    #[schema(max_length = 64)]
    language: Option<String>,
    /// Whether the user is told when somebody mentions them (`mention`).
    notify_mentions: Option<bool>,
    /// Whether the user is told when somebody gives them a card (`assignment`).
    notify_assignments: Option<bool>,
    /// Whether the user is told of the new comments on what they watch (`comment`).
    notify_comments: Option<bool>,
    /// Whether the user is told when a card or review is due soon (`due_soon`).
    notify_due: Option<bool>,
}

/// The bytes of a file, as the body of an answer.
#[derive(Debug, ToSchema)]
#[schema(value_type = String, format = Binary)]
pub(crate) struct Binary(Vec<u8>);

/// A form with one file.
#[derive(Debug, ToSchema)]
pub(crate) struct FileForm {
    /// The file. An upload needs the part to have a file name; an archive to import
    /// does not.
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
}

/// A multipart form uploading a spreadsheet to preview before importing it as the cards
/// of a board.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct SpreadsheetPreviewForm {
    /// The `.csv`, `.tsv` or `.xlsx` file (with a file name), of at most 16 MiB.
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
    /// The name of the sheet of a workbook to preview; left out, its first visible sheet
    /// with cells.
    #[schema(nullable = false)]
    sheet: Option<String>,
    /// The board the cards would be added to; left out for a new board. Checked as the
    /// import into it is: 403 or 404 unless the caller may add cards to it.
    #[schema(nullable = false)]
    board_id: Option<String>,
}

/// A multipart form uploading a spreadsheet to import as the cards of a board.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct SpreadsheetImportForm {
    /// The `.csv`, `.tsv` or `.xlsx` file (with a file name), of at most 16 MiB.
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
    /// How the import reads the file, as JSON text; left out, every column as its
    /// preview infers it.
    #[schema(nullable = false)]
    options: Option<fvoci_model::SpreadsheetImportOptions>,
}

/// A multipart form uploading a `.hwp`, `.hwpx`, or `.docx` document to import as a wiki
/// page.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
pub(crate) struct ImportPageForm {
    /// The `.hwp`, `.hwpx`, or `.docx` document file (with a file name).
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
    /// Optional identifier of the parent page in the same wiki; left out or empty for the
    /// top of the wiki.
    #[schema(nullable = false)]
    parent_id: Option<String>,
    /// Optional explicit page title; left out or blank to derive from the uploaded file
    /// name without its extension.
    #[schema(nullable = false)]
    title: Option<String>,
}
