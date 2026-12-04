//! A spreadsheet imported as the cards of a board: its preview, a new board of it, and
//! its cards added to a board that is there. Each is a `multipart/form-data` form whose
//! part `file` is the spreadsheet; its body is read as far as the file may be.

use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Path};
use axum::http::HeaderMap;
use axum::http::header::CONTENT_LENGTH;
use fvoci_model::{
    Problem, SPREADSHEET_MAX_BYTES, SpreadsheetBoardImported, SpreadsheetCardsImported,
    SpreadsheetImportOptions, SpreadsheetPreview,
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::contract::bodies::{SpreadsheetImportForm, SpreadsheetPreviewForm};
use super::contract::params::{AcceptLanguage, BoardId, MemberWorkspaceId};
use super::contract::tag;
use super::files::NOT_MULTIPART;
use super::limits;
use super::wikis::{read_file_field_bounded, read_text_field_bounded};
use super::workspace::InWorkspace;
use super::{ApiResult, accept_language, created, json_response};
use crate::app::{App, SpreadsheetUpload, check_file_name, require_spreadsheet_board};
use crate::error::{AppError, Reason};

/// What the user who may not make boards in the workspace is told.
const CREATE_BOARD_DENIED: &str = "access denied to create board";

/// The part of the form that is the spreadsheet.
const FILE_FIELD: &str = "file";
/// What a form without the spreadsheet is told.
const NO_FILE_PART: &str = "the request has no part named `file` with a file name";
/// What a form may hold besides its file: its other parts and their headers.
const FORM_ALLOWANCE: u64 = 128 * 1024;
/// The most parts a form has.
const MAX_FIELDS: usize = 8;
/// The longest part `options` is.
const MAX_OPTIONS_BYTES: usize = 64 * 1024;
/// The longest part `sheet` or `boardId` is.
const MAX_NAME_BYTES: usize = 1024;

/// Spreadsheet import routes: their bodies are bounded by the largest spreadsheet.
pub(super) fn upload_routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(handle_preview_spreadsheet))
        .routes(routes!(handle_import_spreadsheet_board))
        .routes(routes!(handle_import_spreadsheet_cards))
}

/// A form as it was read.
#[derive(Debug)]
struct SpreadsheetForm {
    upload: SpreadsheetUpload,
    sheet: Option<String>,
    board_id: Option<String>,
    options: SpreadsheetImportOptions,
}

/// Reads the form of a spreadsheet import: a body that says it is longer than the
/// largest spreadsheet and its other parts is refused (413 `file_too_large`) unread,
/// and what is left of a form that is refused is read to its end.
async fn read_form(
    headers: &HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> Result<SpreadsheetForm, AppError> {
    let mut multipart = multipart.map_err(|_| AppError::bad_request(NOT_MULTIPART))?;
    let declared = headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if declared.is_some_and(|length| length > SPREADSHEET_MAX_BYTES.saturating_add(FORM_ALLOWANCE))
    {
        if !limits::waits_to_send(headers) {
            limits::discard(&mut multipart, 0).await;
        }
        return Err(
            AppError::payload_too_large(SPREADSHEET_MAX_BYTES).with_reason(Reason::FileTooLarge)
        );
    }
    match read_parts(&mut multipart).await {
        Ok(form) => Ok(form),
        Err(error) => {
            limits::discard(&mut multipart, 0).await;
            Err(error)
        }
    }
}

async fn read_parts(multipart: &mut Multipart) -> Result<SpreadsheetForm, AppError> {
    let mut upload = None;
    let mut sheet = None;
    let mut board_id = None;
    let mut options = None;
    let mut fields_seen = 0_usize;
    loop {
        let field = tokio::time::timeout(crate::app::PART_IDLE_TIMEOUT, multipart.next_field())
            .await
            .map_err(|_| AppError::bad_request("the upload timed out waiting for data"))?
            .map_err(|error| AppError::bad_request(error.to_string()))?;
        let Some(field) = field else {
            break;
        };
        fields_seen += 1;
        if fields_seen > MAX_FIELDS {
            return Err(AppError::bad_request("too many multipart form fields"));
        }
        match field.name() {
            Some(FILE_FIELD) => {
                if upload.is_some() {
                    return Err(AppError::bad_request(
                        "the form carries more than one `file` part",
                    )
                    .with_parameter(FILE_FIELD));
                }
                let Some(file_name) = field.file_name().map(str::to_owned) else {
                    return Err(AppError::bad_request(NO_FILE_PART).with_parameter(FILE_FIELD));
                };
                if let Err(unfit) = check_file_name(&file_name) {
                    let refusal = format_args!("the file name of the part `file` {unfit}");
                    return Err(AppError::bad_request(refusal).with_parameter(FILE_FIELD));
                }
                let bytes = read_file_field_bounded(field, SPREADSHEET_MAX_BYTES).await?;
                upload = Some(SpreadsheetUpload { file_name, bytes });
            }
            Some("sheet") => {
                sheet = Some(read_text_field_bounded(field, MAX_NAME_BYTES, "sheet").await?);
            }
            Some("boardId") => {
                let id = read_text_field_bounded(field, MAX_NAME_BYTES, "boardId").await?;
                board_id = Some(id).filter(|id| !id.is_empty());
            }
            Some("options") => {
                let text = read_text_field_bounded(field, MAX_OPTIONS_BYTES, "options").await?;
                let read = serde_json::from_str(&text).map_err(|error| {
                    AppError::bad_request(format_args!("the part `options` is no options: {error}"))
                        .with_parameter("options")
                })?;
                options = Some(read);
            }
            _ => {
                let _ = read_text_field_bounded(field, MAX_NAME_BYTES, "field").await?;
            }
        }
    }
    let Some(upload) = upload else {
        return Err(AppError::bad_request(NO_FILE_PART).with_parameter(FILE_FIELD));
    };
    Ok(SpreadsheetForm {
        upload,
        sheet,
        board_id,
        options: options.unwrap_or_default(),
    })
}

/// Preview a spreadsheet to import as cards
///
/// Reads a `.csv`, `.tsv` (UTF-8 with or without its byte order mark, UTF-16 with it,
/// or CP949/EUC-KR) or `.xlsx` file and answers with its sheets, the header and first
/// ten rows of the sheet `sheet` (left out, the first visible one with cells), what each
/// column is inferred as, and how many rows it has. Nothing is stored. Without `boardId`
/// it is for a new board, for whoever makes boards in the workspace (a guest is 403);
/// with it, for whoever may add cards to that board (403, or 404 for a board that is not
/// there for them).
///
/// A body past 16 MiB is 413 (`file_too_large`); a file that is no spreadsheet read
/// (`spreadsheet_unsupported`), an encrypted workbook (`spreadsheet_encrypted`), a corrupt
/// one or text in no encoding read (`spreadsheet_unreadable`), one past a bound
/// (`spreadsheet_too_large`: 32 MiB unpacked, 32 sheets, 64 columns, 5,000 rows, a cell
/// of 64 KiB), a sheet name it lacks (`spreadsheet_sheet_missing`) and a sheet with
/// nothing in it (`spreadsheet_empty`) are 422.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/boards/preview-spreadsheet",
    operation_id = "previewSpreadsheet",
    tag = tag::CONTAINERS,
    params(MemberWorkspaceId),
    request_body(content = SpreadsheetPreviewForm, content_type = "multipart/form-data"),
    responses(
        (status = 200, description = "The spreadsheet's preview.", body = SpreadsheetPreview),
        (
            status = 422,
            description = "The file cannot be read as a spreadsheet (`spreadsheet_unsupported`, `spreadsheet_encrypted`, `spreadsheet_unreadable`, `spreadsheet_too_large`, `spreadsheet_sheet_missing`, `spreadsheet_empty`).",
            body = Problem,
            content_type = "application/problem+json",
        ),
    ),
)]
async fn handle_preview_spreadsheet(
    ws: InWorkspace,
    headers: HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> ApiResult {
    let form = read_form(&headers, multipart).await?;
    let preview = if let Some(board_id) = form.board_id.as_deref() {
        let on = ws.app.reach(&ws.caller.user_id, board_id).await?;
        ws.app
            .preview_spreadsheet(Some(&on), form.upload, form.sheet)
            .await?
    } else {
        ws.require_container_maker(CREATE_BOARD_DENIED)?;
        ws.app
            .preview_spreadsheet(None, form.upload, form.sheet)
            .await?
    };
    Ok(json_response(&preview))
}

/// Make a board of a spreadsheet
///
/// Makes a board of the `.csv`, `.tsv` or `.xlsx` file in one transaction: its title
/// (`boardTitle`, else the file's name without its extension), a property for each column
/// `options.columns` maps to a new one (`newProperty`, of its `propertyType`; a
/// `select` or `multiSelect` with the labels its rows name), a card for each row with
/// something in the columns mapped (titled by the column mapped to `title`, with the
/// Markdown of the one mapped to `body` as its body), a table view, and, where a property
/// is a `select`, a kanban view grouped by the first. Columns left out of a non-empty
/// `columns` are skipped; without `columns`, each is mapped as the preview infers it. A
/// value that does not fit its property is left out with a warning.
///
/// The user becomes the board's admin, as `createBoard` makes one; a guest is 403. A
/// mapping that is no mapping of the sheet's columns is 400 under `/columns/N`; what
/// `previewSpreadsheet` refuses is refused alike, and rows whose cards would hold more
/// than 32 MiB of values and bodies together are 422 (`spreadsheet_too_large`). An image
/// or a file a body's Markdown names (`fvoci-file://`) is left out with a warning
/// (`bodyDropped`): an import brings no files.
///
/// It is an import as `importArchive` is: a user runs one import at a time, and the
/// server as many as its setting `max_concurrent_imports` (2 unless set). Over either it
/// is 429 with the reason `import_running` or `server_imports_busy`.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/boards/import-spreadsheet",
    operation_id = "importSpreadsheetBoard",
    tag = tag::CONTAINERS,
    params(MemberWorkspaceId, AcceptLanguage),
    request_body(content = SpreadsheetImportForm, content_type = "multipart/form-data"),
    responses(
        (status = 201, description = "The board that was made.", body = SpreadsheetBoardImported),
        (
            status = 422,
            description = "The file cannot be read as a spreadsheet, as for `previewSpreadsheet`, or its rows' cards would hold more than 32 MiB together (`spreadsheet_too_large`).",
            body = Problem,
            content_type = "application/problem+json",
        ),
        (
            status = 429,
            description = "The user runs an import already (`import_running`), or the server as many as it may (`server_imports_busy`).",
            body = Problem,
            content_type = "application/problem+json",
        ),
    ),
)]
async fn handle_import_spreadsheet_board(
    ws: InWorkspace,
    headers: HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> ApiResult {
    if let Err(refused) = ws.require_container_maker(CREATE_BOARD_DENIED) {
        if let Ok(mut multipart) = multipart {
            limits::discard(&mut multipart, 0).await;
        }
        return Err(refused);
    }
    let form = read_form(&headers, multipart).await?;
    let imported = ws
        .app
        .import_spreadsheet_board(
            &ws.workspace_id,
            &ws.caller.user_id,
            form.upload,
            form.options,
            accept_language(&headers),
        )
        .await?;
    Ok(created(&imported))
}

/// Add a spreadsheet's rows to a board as cards
///
/// Adds a card for each row of the `.csv`, `.tsv` or `.xlsx` file with something in the
/// columns `options.columns` maps, after the board's last card, in one transaction: a
/// column is the cards' titles (`title`), their bodies in Markdown (`body`), a property of
/// the board (`property`, by `propertyId`), a property to add (`newProperty`), or
/// nothing (`skip`). The options rows name that a `select` or `multiSelect` property
/// lacks are added to it. A value that does not fit its property is left out with a
/// warning.
///
/// For whoever may add cards to the board (403, or 404 for a board that is not there
/// for them or no board of cards); one whose mapping adds a property, for whoever may
/// change its properties too (403). Where the caller may not, a property gets no
/// options, and a value naming one it lacks is left out with a warning. A mapping that
/// is no mapping of the sheet's columns onto the board is 400 under `/columns/N`; a
/// property mapped to that the board no longer has, or that is of a type that takes no
/// values from a spreadsheet now, is 409; what `previewSpreadsheet` and
/// `importSpreadsheetBoard` refuse is refused alike, and an import is one of the user's
/// and the server's imports as there (429). The board's listeners hear of the board,
/// where its properties changed, and of each card.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/boards/{boardId}/import-spreadsheet",
    operation_id = "importSpreadsheetCards",
    tag = tag::CONTAINERS,
    params(MemberWorkspaceId, BoardId),
    request_body(content = SpreadsheetImportForm, content_type = "multipart/form-data"),
    responses(
        (status = 201, description = "The cards that were added.", body = SpreadsheetCardsImported),
        (
            status = 422,
            description = "The file cannot be read as a spreadsheet, as for `previewSpreadsheet`, or its rows' cards would hold more than 32 MiB together (`spreadsheet_too_large`).",
            body = Problem,
            content_type = "application/problem+json",
        ),
        (
            status = 429,
            description = "The user runs an import already (`import_running`), or the server as many as it may (`server_imports_busy`).",
            body = Problem,
            content_type = "application/problem+json",
        ),
    ),
)]
async fn handle_import_spreadsheet_cards(
    ws: InWorkspace,
    Path((_, board_id)): Path<(String, String)>,
    headers: HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> ApiResult {
    let on = ws.app.reach(&ws.caller.user_id, &board_id).await?;
    // Who may not add cards to the board is refused before the file is read.
    if let Err(refused) = require_spreadsheet_board(&on) {
        if let Ok(mut multipart) = multipart {
            limits::discard(&mut multipart, 0).await;
        }
        return Err(refused);
    }
    let form = read_form(&headers, multipart).await?;
    let imported = ws
        .app
        .import_spreadsheet_cards(&on, form.upload, form.options)
        .await?;
    Ok(created(&imported))
}
