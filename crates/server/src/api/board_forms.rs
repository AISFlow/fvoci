//! The intake forms of a board: what its admins manage under
//! `/w/{workspaceId}/boards/{boardId}/forms`, with a session, and what whoever holds a
//! form's address reads and sends under `/forms/{token}`, with none.
//!
//! The routes of an address look at nothing of the request but the token, the body and
//! the client's address. A token that opens no form that takes cards (one turned off,
//! given a new token or deleted, of a board in the trash, or of an organization with its
//! public links off) answers 404 as any other does, and counts against the client's
//! address as a shared board's does (`App::shared_reads`); each card sent counts
//! against it too (`App::form_submissions`).

use std::net::IpAddr;

use axum::body::Bytes;
use axum::extract::rejection::RawPathParamsRejection;
use axum::extract::{FromRequestParts, Path, RawPathParams};
use axum::http::request::Parts;
use fvoci_model::{
    BoardForm, BoardFormPatch, BoardFormSettings, FormConsentRecord, FormSubmission, FormSubmitted,
    OrgKind, PublicBoardForm,
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::contract::bodies::NewBoardForm;
use super::contract::params::{BoardId, CardId, FormId, FormToken, MemberWorkspaceId};
use super::contract::tag;
use super::workspace::InWorkspace;
use super::{
    ApiResult, created, decode_object, json_response, no_content, require_container_permission,
};
use crate::app::{App, OpenBoardForm};
use crate::client_address::ClientAddress;
use crate::error::{AppError, Reason};
use crate::permissions::ContainerPermission;

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(handle_list_board_forms, handle_create_board_form))
        .routes(routes!(handle_update_board_form, handle_delete_board_form))
        .routes(routes!(handle_rotate_board_form_token))
        .routes(routes!(handle_get_card_form_consent))
}

/// The routes of a form's address, which look at no session.
pub(super) fn public_routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(handle_get_public_form))
        .routes(routes!(handle_submit_public_form))
}

/// The board of the path, for one who may manage its forms: its admins, in an
/// organization people share. A board of a user's own space, and a template, has no
/// forms: it is not there for these routes.
async fn admin_of(ws: &InWorkspace, board_id: &str) -> Result<(), AppError> {
    if ws.kind == OrgKind::Personal {
        return Err(AppError::not_found("board"));
    }
    require_container_permission(
        &ws.app,
        &ws.caller.user_id,
        board_id,
        ContainerPermission::Share,
        "access denied to the forms of the board",
    )
    .await?;
    if ws.app.container(board_id).await?.is_template {
        return Err(AppError::not_found("board"));
    }
    Ok(())
}

/// Refuses to turn a form on while the server is configured without public links.
fn may_take_cards(ws: &InWorkspace) -> Result<(), AppError> {
    if ws.app.config().allow_public_links {
        return Ok(());
    }
    Err(
        AppError::forbidden("public sharing is turned off on this server")
            .with_reason(Reason::SharingDisabled),
    )
}

/// The intake forms of a board
///
/// The forms of the board, the oldest first, with their tokens, how many cards each took
/// (`submissionCount`) and how many of them each option of its assignment was drawn for
/// (`assignmentCounts`). For the board's admins (403 for anybody else who sees it); a
/// board of the user's own space has none, and is not there (404).
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/boards/{boardId}/forms",
    operation_id = "listBoardForms",
    tag = tag::FORMS,
    params(MemberWorkspaceId, BoardId),
    responses((status = 200, description = "The forms.", body = Vec<BoardForm>)),
)]
async fn handle_list_board_forms(
    ws: InWorkspace,
    Path((_, board_id)): Path<(String, String)>,
) -> ApiResult {
    admin_of(&ws, &board_id).await?;
    Ok(json_response(&ws.app.board_forms(&board_id).await?))
}

/// Make an intake form of a board
///
/// Makes a form whose address (`/forms/{token}`, the token the server makes) takes
/// cards for the board from anybody who holds it, without an account. It asks for the
/// card's title, a note that becomes its body, and the values of at most 50 of the
/// board's properties (`fields`) of the types `text`, `number`, `select`,
/// `multiSelect`, `date`, `checkbox`, `url`, `email` and `phone`; a field may be shown
/// only while an earlier `select` or `checkbox` field has a value (`showWhen`). It may
/// set values unasked (`defaultProperties`), ask for consent (`consentRequired`), and
/// draw an option of a `select` property for each card (`randomAssignment`). Settings
/// that do not fit the board's properties are refused (400) at the member at fault; a
/// board has at most 20 forms. For the board's admins (403 for anybody else). A form
/// that takes cards (`enabled`) is refused with 403 and the reason `public_links_off`
/// while the organization has its public links off, and with 403 and the reason
/// `sharing_disabled` where the server is configured without public links.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/boards/{boardId}/forms",
    operation_id = "createBoardForm",
    tag = tag::FORMS,
    params(MemberWorkspaceId, BoardId),
    request_body = NewBoardForm,
    responses((status = 201, description = "The form, with its token.", body = BoardForm)),
)]
async fn handle_create_board_form(
    ws: InWorkspace,
    Path((_, board_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    // Asked before the body is read, as every route asks.
    admin_of(&ws, &board_id).await?;
    let settings: BoardFormSettings = decode_object(&body)?;
    if settings.enabled {
        may_take_cards(&ws)?;
    }
    let form = ws
        .app
        .create_board_form(&board_id, settings, &ws.caller.user_id)
        .await?;
    Ok(created(&form))
}

/// Change an intake form of a board
///
/// Changes what the patch sends of the form's settings, as `createBoardForm` takes
/// them, and keeps the rest; `randomAssignment` set to `null` takes the assignment
/// away, and an assignment of another property counts its draws anew. Turning the form
/// on is refused as making one that takes cards is; turning it off never is. For the
/// board's admins; a form of another board is not there (404).
#[utoipa::path(
    patch,
    path = "/w/{workspaceId}/boards/{boardId}/forms/{formId}",
    operation_id = "updateBoardForm",
    tag = tag::FORMS,
    params(MemberWorkspaceId, BoardId, FormId),
    request_body = BoardFormPatch,
    responses((status = 200, description = "The form as it is now.", body = BoardForm)),
)]
async fn handle_update_board_form(
    ws: InWorkspace,
    Path((_, board_id, form_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    admin_of(&ws, &board_id).await?;
    let patch: BoardFormPatch = decode_object(&body)?;
    if patch.enabled == Some(true) {
        may_take_cards(&ws)?;
    }
    let form = ws.app.update_board_form(&board_id, &form_id, patch).await?;
    Ok(json_response(&form))
}

/// Delete an intake form of a board
///
/// Deletes the form: its address opens nothing from then on, and the cards it took
/// stay on the board. For the board's admins; a form of another board is not there
/// (404).
#[utoipa::path(
    delete,
    path = "/w/{workspaceId}/boards/{boardId}/forms/{formId}",
    operation_id = "deleteBoardForm",
    tag = tag::FORMS,
    params(MemberWorkspaceId, BoardId, FormId),
    responses((status = 204, description = "The form is deleted.")),
)]
async fn handle_delete_board_form(
    ws: InWorkspace,
    Path((_, board_id, form_id)): Path<(String, String, String)>,
) -> ApiResult {
    admin_of(&ws, &board_id).await?;
    ws.app.delete_board_form(&board_id, &form_id).await?;
    Ok(no_content())
}

/// Give an intake form a new token
///
/// Gives the form a new token the server makes: its old address opens nothing from
/// then on (404). For the board's admins; a form of another board is not there (404).
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/boards/{boardId}/forms/{formId}/rotate-token",
    operation_id = "rotateBoardFormToken",
    tag = tag::FORMS,
    params(MemberWorkspaceId, BoardId, FormId),
    responses((status = 200, description = "The form, with its new token.", body = BoardForm)),
)]
async fn handle_rotate_board_form_token(
    ws: InWorkspace,
    Path((_, board_id, form_id)): Path<(String, String, String)>,
) -> ApiResult {
    admin_of(&ws, &board_id).await?;
    let form = ws.app.rotate_board_form_token(&board_id, &form_id).await?;
    Ok(json_response(&form))
}

/// A form's address as a request names it, once the client's address may ask: the
/// token of the path, with the application before the wall of any organization.
///
/// Extraction fails with 429 for an address that has had too many answers that opened
/// nothing of late.
#[derive(Debug)]
struct FormAddress {
    /// The application, before the wall of any organization.
    app: App,
    /// The token of the path.
    token: String,
    /// The client's address.
    address: Option<IpAddr>,
}

/// The path parameter that holds a form's token.
const TOKEN: &str = "token";

impl FormAddress {
    /// The answer to an address whose token opens no form that takes cards, counted
    /// against the client's address.
    fn opens_nothing(&self) -> AppError {
        self.app.shared_reads().failed(self.address);
        AppError::not_found("form")
    }
}

impl FromRequestParts<App> for FormAddress {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Self::Rejection> {
        let address = parts
            .extensions
            .get::<ClientAddress>()
            .and_then(|address| address.0);
        app.shared_reads().admit(address)?;
        let token = match RawPathParams::from_request_parts(parts, app).await {
            Ok(params) => params
                .iter()
                .find(|(name, _)| *name == TOKEN)
                .map(|(_, value)| value.to_owned())
                .ok_or_else(|| AppError::internal("the route names no form"))?,
            // A path that is no text is the token of no form.
            Err(RawPathParamsRejection::InvalidUtf8InPathParam(_)) => String::new(),
            Err(_) => return Err(AppError::internal("the route has no path parameters")),
        };
        Ok(Self {
            app: app.clone(),
            token,
            address,
        })
    }
}

/// The intake form the token of the path opens, while it takes cards: the application
/// behind the wall of its organization, reaching boards alone.
///
/// Extraction fails with 404 unless the token opens a form that takes cards, and with
/// 429 for an address that has had too many such answers of late.
#[derive(Debug)]
struct InForm {
    /// The application, reaching the rows of the form's organization.
    app: App,
    /// The form.
    form: OpenBoardForm,
    /// The token of the path, which a card is sent under.
    token: String,
    /// The client's address.
    address: Option<IpAddr>,
}

impl FromRequestParts<App> for InForm {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Self::Rejection> {
        let at = FormAddress::from_request_parts(parts, app).await?;
        let Some((app, form)) = at.app.enter_board_form(&at.token).await? else {
            return Err(at.opens_nothing());
        };
        app.note_organization();
        Ok(Self {
            app,
            form,
            token: at.token,
            address: at.address,
        })
    }
}

/// An intake form, as whoever holds its address reads it
///
/// What the form asks: its title, description and the labels of its title field and
/// its button, whether it asks for consent and in which words (`consentText`) with
/// their digest (`consentDigest`, the SHA-256 of the text's UTF-8 bytes in lowercase
/// hexadecimal, told only where consent is asked for), and its questions in order, each with the type of its answer, the options of a `select` or `multiSelect`,
/// whether it must be answered, and the earlier question whose answer shows it
/// (`showWhen`). A question of a property the board no longer has, or that waits for a
/// value no longer there, is left out. Nothing else of the board is told: not the
/// board, its workspace or organization, who made the form, the values it sets unasked,
/// what it draws, or how many cards it took. The token, the form, its board and the
/// policy of its organization are read in one snapshot: a new token or a change of the
/// form or its board committed meanwhile is all of what is answered, or none of it. No
/// session is needed, and one that comes along is not looked at. 404 unless the token
/// opens a form that takes cards; 429 for an address that has had many such answers
/// within a minute.
#[utoipa::path(
    get,
    path = "/forms/{token}",
    operation_id = "getPublicForm",
    tag = tag::FORMS,
    params(FormToken),
    security(()),
    responses((status = 200, description = "The form.", body = PublicBoardForm)),
)]
async fn handle_get_public_form(at: FormAddress) -> ApiResult {
    let Some(public) = at.app.public_board_form(&at.token).await? else {
        return Err(at.opens_nothing());
    };
    Ok(json_response(&public))
}

/// Send a card to an intake form
///
/// Sends the form a card: its `title` (required), a `note` that becomes its body, the
/// answers to the form's questions by property (`values`), and `consentAccepted`,
/// required true where the form asks for consent, with `consentDigest`, the digest of
/// the words agreed to as `getPublicForm` told it. Consent is taken only to the words
/// the form has as the card is stored: a digest of other words, or none where the form
/// asks for consent (it asks where it did not when it was read), is answered 409 with
/// the reason `consent_changed`, and nothing is stored. A question that its `showWhen`
/// hides needs no answer, and what is sent for it is dropped; one that is shown and
/// required must be answered, and every answer must fit its property: a choice its
/// `select` or `multiSelect` no longer offers (taken away or replaced since the form
/// was read) is refused under `/values/<propertyId>` with the reason `unknown_option`.
/// What is refused is answered 400 with every member at fault. The card is made by nobody, with the values
/// the form sets unasked over the answers, and the option its assignment draws; it is
/// counted as the form's in the same transaction, with the words agreed to and when,
/// which the board's admins read (`getCardFormConsent`), and whoever follows the board is
/// told. The answers are checked against the form, the board's properties and the
/// organization's policy as they are when the card is stored: the policy is held
/// against a change meanwhile, so that no card is taken once public links are off. The answer is the form's
/// thank-you message. No session is needed, and one that comes along is not looked at.
/// 404 unless the token opens a form that takes cards; 429 for an address that sent 30
/// cards within ten minutes.
#[utoipa::path(
    post,
    path = "/forms/{token}/submit",
    operation_id = "submitPublicForm",
    tag = tag::FORMS,
    params(FormToken),
    security(()),
    request_body = FormSubmission,
    responses((status = 200, description = "The card is taken.", body = FormSubmitted)),
)]
async fn handle_submit_public_form(form: InForm, body: Bytes) -> ApiResult {
    form.app.form_submissions().take(form.address)?;
    let submission: FormSubmission = decode_object(&body)?;
    let submitted: FormSubmitted = form
        .app
        .submit_board_form(&form.form, &form.token, &submission)
        .await?;
    Ok(json_response(&submitted))
}

/// What a card was sent agreeing to through an intake form
///
/// For the board's admins, as the routes of its forms are: the consent text of the
/// form as it was when the card was sent through it (`consentText`), its digest
/// (`consentDigest`, as the form told it and the submission sent it back), the form
/// (`formId`, empty once the form is deleted) and when (`acceptedAt`). It is kept while
/// the card is in the trash, and read again once the card is restored; it goes when the
/// card does. 404 for a card the board does not have (one in its trash too), and for one
/// that was not sent through a form that asked for consent.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/boards/{boardId}/cards/{cardId}/form-consent",
    operation_id = "getCardFormConsent",
    tag = tag::FORMS,
    params(MemberWorkspaceId, BoardId, CardId),
    responses((status = 200, description = "What the card was sent agreeing to.", body = FormConsentRecord)),
)]
async fn handle_get_card_form_consent(
    ws: InWorkspace,
    Path((_, board_id, card_id)): Path<(String, String, String)>,
) -> ApiResult {
    admin_of(&ws, &board_id).await?;
    let consent = ws.app.board_form_consent(&board_id, &card_id).await?;
    Ok(json_response(&consent))
}
