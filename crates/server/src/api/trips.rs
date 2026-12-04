//! `ContainerKind::Trip` HTTP routes: listing, creation, 4-tab snapshot, settings,
//! travelers, Tab 1 itinerary stops, day ripple shift, Plan B wishlist promote/demote,
//! and bounded `.xlsx` workbook import.
//!
//! All routes enter behind [`InTrip`], isolating trips from boards, wikis, courses, and
//! diaries (0% diary access).

use axum::body::Bytes;
use axum::extract::multipart::{Field, MultipartRejection};
use axum::extract::{DefaultBodyLimit, Multipart, Path};
use axum::http::HeaderMap;
use axum::http::header::CONTENT_LENGTH;
use fvoci_model::{
    Container, ContainerKind, ContainerVisibility, MinimumRole, NewTripStop, NewTripTraveler,
    NewTripWishlistItem, TripDayShiftRequest, TripDayShiftResult, TripImportResult, TripSettings,
    TripSettingsUpdate, TripSnapshot, TripStop, TripStopDemoteRequest, TripStopPatch, TripTraveler,
    TripTravelerPatch, TripWishlistItem, TripWishlistItemPatch, TripWishlistPromoteRequest,
};
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::contract::params::{
    MemberWorkspaceId, TripDayDate, TripId, TripStopId, TripTravelerId, TripWishlistItemId,
};
use super::contract::tag;
use super::limits;
use super::workspace::InTrip;
use super::{ApiResult, created, decode_object, json_response, no_content};
use crate::app::{App, MAX_XLSX_UPLOAD_BYTES, check_file_name};
use crate::error::{AppError, Reason};

const IMPORT_FILE_FIELD: &str = "file";
const MAX_IMPORT_FIELDS: usize = 8;
const MAX_IMPORT_TITLE_BYTES: usize = 1024;
const IMPORT_FORM_ALLOWANCE: u64 = 64 * 1024;

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(handle_list_trips, handle_create_trip))
        .routes(routes!(handle_get_trip))
        .routes(routes!(handle_put_trip_settings))
        .routes(routes!(
            handle_list_trip_travelers,
            handle_create_trip_traveler
        ))
        .routes(routes!(
            handle_patch_trip_traveler,
            handle_delete_trip_traveler
        ))
        .routes(routes!(handle_list_trip_stops, handle_create_trip_stop))
        .routes(routes!(handle_patch_trip_stop, handle_delete_trip_stop))
        .routes(routes!(handle_shift_trip_day))
        .routes(routes!(handle_demote_trip_stop))
        .routes(routes!(
            handle_list_trip_wishlist,
            handle_create_trip_wishlist_item
        ))
        .routes(routes!(
            handle_patch_trip_wishlist_item,
            handle_delete_trip_wishlist_item
        ))
        .routes(routes!(handle_promote_trip_wishlist_item))
}

pub(super) fn upload_routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(handle_import_trip_xlsx))
        .layer(DefaultBodyLimit::max(
            MAX_XLSX_UPLOAD_BYTES + usize::try_from(IMPORT_FORM_ALLOWANCE).unwrap_or(65_536),
        ))
}

fn default_trip_minimum_role() -> MinimumRole {
    MinimumRole::Editor
}

/// Request payload for `POST /api/v1/w/{workspaceId}/trips`.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct NewTrip {
    /// Whether the trip is `open` to workspace workers or `private` to invited members.
    visibility: ContainerVisibility,
    /// Minimum role for members joining an open trip; defaults to `editor`.
    #[serde(default = "default_trip_minimum_role")]
    minimum_role: MinimumRole,
    /// Trip title; defaults to empty.
    #[serde(default)]
    title: String,
    /// Trip description; defaults to empty.
    #[serde(default)]
    description: String,
    /// Trip icon (typically an emoji); defaults to empty.
    #[serde(default)]
    icon: String,
}

/// Multipart form for importing a multi-sheet `.xlsx` travel workbook into a new Trip.
#[derive(Debug, ToSchema)]
#[schema(rename_all = "camelCase")]
#[expect(dead_code, reason = "describes the multipart upload body in OpenAPI")]
pub(crate) struct ImportTripXlsxForm {
    /// The `.xlsx` workbook file (at most 32 MiB).
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
    /// Optional fallback trip title when the workbook does not specify one.
    #[schema(nullable = false)]
    title: Option<String>,
}

/// List trips in a workspace
///
/// Returns every `ContainerKind::Trip` container the caller can read in the workspace,
/// ordered by `createdAt` descending, then by `id`.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips",
    operation_id = "listTrips",
    tag = tag::TRIPS,
    params(MemberWorkspaceId),
    responses((status = 200, description = "Trips in the workspace.", body = Vec<Container>)),
)]
async fn handle_list_trips(InTrip(ws): InTrip) -> ApiResult {
    let trips = ws
        .app
        .list_trips(&ws.caller.user_id, &ws.workspace_id, ws.role)
        .await?;
    Ok(json_response(&trips))
}

/// Create a trip container
///
/// Creates a `ContainerKind::Trip` container, makes the caller its admin, files it under
/// their default category, and initializes `trip_settings` (`allowExternalGeo` defaults to
/// `false` in personal spaces and `true` in shared organizations). Guests are refused (403).
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips",
    operation_id = "createTrip",
    tag = tag::TRIPS,
    params(MemberWorkspaceId),
    request_body = NewTrip,
    responses((status = 201, description = "Created trip container.", body = Container)),
)]
async fn handle_create_trip(InTrip(ws): InTrip, body: Bytes) -> ApiResult {
    ws.require_container_maker("access denied to create trip")?;
    let NewTrip {
        visibility,
        minimum_role,
        title,
        description,
        icon,
    } = decode_object(&body)?;
    let trip = Container {
        workspace_id: ws.workspace_id.clone(),
        visibility,
        kind: ContainerKind::Trip,
        minimum_role,
        title,
        description,
        icon,
        ..Container::default()
    };
    let trip = ws
        .app
        .create_container_with_admin(trip, &ws.caller.user_id)
        .await?;
    Ok(created(&trip))
}

/// Full 4-tab snapshot of a trip
///
/// Returns container metadata, settings, travelers, computed daily rollups (driving vs stay
/// minutes, distance, fuel hints, time-zone shifts, multi-stop Maps URLs), stops with
/// conflict badges, Plan B wishlist, bookings, expenses, settlement transfers, tasks,
/// packing items, contacts, and effective external geo proxy status. Non-trip containers
/// return 404.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}",
    operation_id = "getTrip",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "Full 4-tab trip snapshot.", body = TripSnapshot)),
)]
async fn handle_get_trip(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let snapshot = ws.app.trip_snapshot(&trip_id, &ws.caller.user_id).await?;
    Ok(json_response(&snapshot))
}

/// Update trip settings
///
/// Replaces date range, home/default currencies, exchange rates, trip principles,
/// `allowExternalGeo`, and public-link redaction toggles. Requires editor access.
#[utoipa::path(
    put,
    path = "/w/{workspaceId}/trips/{tripId}/settings",
    operation_id = "putTripSettings",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = TripSettingsUpdate,
    responses((status = 200, description = "Updated trip settings.", body = TripSettings)),
)]
async fn handle_put_trip_settings(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let update: TripSettingsUpdate = decode_object(&body)?;
    let saved = ws
        .app
        .put_trip_settings(&trip_id, &ws.caller.user_id, &update)
        .await?;
    Ok(json_response(&saved))
}

/// List trip travelers
///
/// Returns travelers of the trip ordered by `sortOrder` ascending, then by `id`.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/travelers",
    operation_id = "listTripTravelers",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "Trip travelers.", body = Vec<TripTraveler>)),
)]
async fn handle_list_trip_travelers(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let list = ws
        .app
        .list_trip_travelers(&trip_id, &ws.caller.user_id)
        .await?;
    Ok(json_response(&list))
}

/// Add a traveler to a trip
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/travelers",
    operation_id = "createTripTraveler",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = NewTripTraveler,
    responses((status = 201, description = "Created traveler.", body = TripTraveler)),
)]
async fn handle_create_trip_traveler(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let input: NewTripTraveler = decode_object(&body)?;
    let saved = ws
        .app
        .create_trip_traveler(&trip_id, &ws.caller.user_id, &input)
        .await?;
    Ok(created(&saved))
}

/// Update a trip traveler
#[utoipa::path(
    patch,
    path = "/w/{workspaceId}/trips/{tripId}/travelers/{travelerId}",
    operation_id = "patchTripTraveler",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripTravelerId),
    request_body = TripTravelerPatch,
    responses((status = 200, description = "Updated traveler.", body = TripTraveler)),
)]
async fn handle_patch_trip_traveler(
    InTrip(ws): InTrip,
    Path((_, trip_id, traveler_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let patch: TripTravelerPatch = decode_object(&body)?;
    let saved = ws
        .app
        .patch_trip_traveler(&trip_id, &traveler_id, &ws.caller.user_id, &patch)
        .await?;
    Ok(json_response(&saved))
}

/// Remove a trip traveler
#[utoipa::path(
    delete,
    path = "/w/{workspaceId}/trips/{tripId}/travelers/{travelerId}",
    operation_id = "deleteTripTraveler",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripTravelerId),
    responses((status = 204, description = "Traveler removed.")),
)]
async fn handle_delete_trip_traveler(
    InTrip(ws): InTrip,
    Path((_, trip_id, traveler_id)): Path<(String, String, String)>,
) -> ApiResult {
    ws.app
        .delete_trip_traveler(&trip_id, &traveler_id, &ws.caller.user_id)
        .await?;
    Ok(no_content())
}

/// List trip itinerary stops
///
/// Returns stops with computed stay duration and conflict/hours warnings, ordered by
/// `dayDate` ascending, then `sortOrder`, then `id`.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/stops",
    operation_id = "listTripStops",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "Itinerary stops.", body = Vec<TripStop>)),
)]
async fn handle_list_trip_stops(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let stops = ws.app.list_trip_stops(&trip_id, &ws.caller.user_id).await?;
    Ok(json_response(&stops))
}

/// Create an itinerary stop
///
/// Automatically extracts `(lat, lng)` from `mapsUrl` offline when coordinates are omitted.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/stops",
    operation_id = "createTripStop",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = NewTripStop,
    responses((status = 201, description = "Created itinerary stop.", body = TripStop)),
)]
async fn handle_create_trip_stop(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let input: NewTripStop = decode_object(&body)?;
    let saved = ws
        .app
        .create_trip_stop(&trip_id, &ws.caller.user_id, &input)
        .await?;
    Ok(created(&saved))
}

/// Update an itinerary stop
#[utoipa::path(
    patch,
    path = "/w/{workspaceId}/trips/{tripId}/stops/{stopId}",
    operation_id = "patchTripStop",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripStopId),
    request_body = TripStopPatch,
    responses((status = 200, description = "Updated itinerary stop.", body = TripStop)),
)]
async fn handle_patch_trip_stop(
    InTrip(ws): InTrip,
    Path((_, trip_id, stop_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let patch: TripStopPatch = decode_object(&body)?;
    let saved = ws
        .app
        .patch_trip_stop(&trip_id, &stop_id, &ws.caller.user_id, &patch)
        .await?;
    Ok(json_response(&saved))
}

/// Delete an itinerary stop
#[utoipa::path(
    delete,
    path = "/w/{workspaceId}/trips/{tripId}/stops/{stopId}",
    operation_id = "deleteTripStop",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripStopId),
    responses((status = 204, description = "Itinerary stop deleted.")),
)]
async fn handle_delete_trip_stop(
    InTrip(ws): InTrip,
    Path((_, trip_id, stop_id)): Path<(String, String, String)>,
) -> ApiResult {
    ws.app
        .delete_trip_stop(&trip_id, &stop_id, &ws.caller.user_id)
        .await?;
    Ok(no_content())
}

/// Atomically ripple-shift a day's stops
///
/// Shifts `arriveTime` and `departTime` by `deltaMinutes` for `fromStopId` and every later
/// stop on `dayDate` within a single transaction. Returns 400 and rolls back untouched if
/// any affected stop would cross midnight (`00:00..23:59`).
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/days/{dayDate}/shift",
    operation_id = "shiftTripDay",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripDayDate),
    request_body = TripDayShiftRequest,
    responses((status = 200, description = "Shifted stops.", body = TripDayShiftResult)),
)]
async fn handle_shift_trip_day(
    InTrip(ws): InTrip,
    Path((_, trip_id, day_date)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let req: TripDayShiftRequest = decode_object(&body)?;
    let res = ws
        .app
        .shift_trip_day(&trip_id, &day_date, &ws.caller.user_id, &req)
        .await?;
    Ok(json_response(&res))
}

/// Demote a scheduled stop to the Plan B wishlist
///
/// Atomically removes the stop from the schedule and inserts it into `trip_wishlist`,
/// preserving its geographic coordinates and metadata.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/stops/{stopId}/demote",
    operation_id = "demoteTripStop",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripStopId),
    request_body = TripStopDemoteRequest,
    responses((status = 201, description = "Created wishlist item.", body = TripWishlistItem)),
)]
async fn handle_demote_trip_stop(
    InTrip(ws): InTrip,
    Path((_, trip_id, stop_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let req: TripStopDemoteRequest = if body.is_empty() {
        TripStopDemoteRequest::default()
    } else {
        decode_object(&body)?
    };
    let item = ws
        .app
        .demote_trip_stop(&trip_id, &stop_id, &ws.caller.user_id, &req)
        .await?;
    Ok(created(&item))
}

/// List Plan B wishlist items
///
/// Returns candidate places ordered by `sortOrder` ascending, then by `id`.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/wishlist",
    operation_id = "listTripWishlist",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "Plan B wishlist items.", body = Vec<TripWishlistItem>)),
)]
async fn handle_list_trip_wishlist(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let list = ws
        .app
        .list_trip_wishlist(&trip_id, &ws.caller.user_id)
        .await?;
    Ok(json_response(&list))
}

/// Add a Plan B wishlist item
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/wishlist",
    operation_id = "createTripWishlistItem",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = NewTripWishlistItem,
    responses((status = 201, description = "Created wishlist item.", body = TripWishlistItem)),
)]
async fn handle_create_trip_wishlist_item(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let input: NewTripWishlistItem = decode_object(&body)?;
    let saved = ws
        .app
        .create_trip_wishlist_item(&trip_id, &ws.caller.user_id, &input)
        .await?;
    Ok(created(&saved))
}

/// Update a Plan B wishlist item
#[utoipa::path(
    patch,
    path = "/w/{workspaceId}/trips/{tripId}/wishlist/{itemId}",
    operation_id = "patchTripWishlistItem",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripWishlistItemId),
    request_body = TripWishlistItemPatch,
    responses((status = 200, description = "Updated wishlist item.", body = TripWishlistItem)),
)]
async fn handle_patch_trip_wishlist_item(
    InTrip(ws): InTrip,
    Path((_, trip_id, item_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let patch: TripWishlistItemPatch = decode_object(&body)?;
    let saved = ws
        .app
        .patch_trip_wishlist_item(&trip_id, &item_id, &ws.caller.user_id, &patch)
        .await?;
    Ok(json_response(&saved))
}

/// Delete a Plan B wishlist item
#[utoipa::path(
    delete,
    path = "/w/{workspaceId}/trips/{tripId}/wishlist/{itemId}",
    operation_id = "deleteTripWishlistItem",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripWishlistItemId),
    responses((status = 204, description = "Wishlist item deleted.")),
)]
async fn handle_delete_trip_wishlist_item(
    InTrip(ws): InTrip,
    Path((_, trip_id, item_id)): Path<(String, String, String)>,
) -> ApiResult {
    ws.app
        .delete_trip_wishlist_item(&trip_id, &item_id, &ws.caller.user_id)
        .await?;
    Ok(no_content())
}

/// Promote a Plan B wishlist item into the itinerary
///
/// Atomically deletes the wishlist entry and inserts a scheduled stop on `dayDate`,
/// carrying over its coordinates, Google Place ID, and notes.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/wishlist/{itemId}/promote",
    operation_id = "promoteTripWishlistItem",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripWishlistItemId),
    request_body = TripWishlistPromoteRequest,
    responses((status = 201, description = "Promoted itinerary stop.", body = TripStop)),
)]
async fn handle_promote_trip_wishlist_item(
    InTrip(ws): InTrip,
    Path((_, trip_id, item_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let req: TripWishlistPromoteRequest = decode_object(&body)?;
    let stop = ws
        .app
        .promote_trip_wishlist_item(&trip_id, &item_id, &ws.caller.user_id, &req)
        .await?;
    Ok(created(&stop))
}

/// Import an `.xlsx` travel workbook into a new Trip
///
/// Parses a bounded `.xlsx` workbook (at most 32 MiB compressed and 32 MiB decompressed)
/// across itinerary, wishlist, bookings, travelers, expenses, tasks, packing, and contacts
/// sheets, extracting coordinates from `=HYPERLINK(...)` and Google Maps links offline.
/// Malformed files or ZIP bombs return 422. Guests are refused (403).
///
/// It is an import as `importArchive` is: a user runs one import at a time, and the
/// server as many as its setting `max_concurrent_imports` (2 unless set). Over either it
/// is 429 with the reason `import_running` or `server_imports_busy`.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/import-xlsx",
    operation_id = "importTripXlsx",
    tag = tag::TRIPS,
    params(MemberWorkspaceId),
    request_body(content = ImportTripXlsxForm, content_type = "multipart/form-data"),
    responses((status = 201, description = "Imported trip container and row counts.", body = TripImportResult)),
)]
async fn handle_import_trip_xlsx(
    InTrip(ws): InTrip,
    headers: HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> ApiResult {
    ws.require_container_maker("access denied to import trip")?;
    let max_bytes = u64::try_from(MAX_XLSX_UPLOAD_BYTES).unwrap_or(u64::MAX);
    let mut multipart =
        multipart.map_err(|_| AppError::bad_request("expected multipart/form-data body"))?;
    let declared = headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|len| len > max_bytes.saturating_add(IMPORT_FORM_ALLOWANCE)) {
        if !limits::waits_to_send(&headers) {
            limits::discard(&mut multipart, 0).await;
        }
        return Err(AppError::payload_too_large(max_bytes).with_reason(Reason::FileTooLarge));
    }
    let (filename, bytes, title) = match read_xlsx_form(&mut multipart, max_bytes).await {
        Ok(data) => data,
        Err(err) => {
            limits::discard(&mut multipart, 0).await;
            return Err(err);
        }
    };
    let fallback_title = title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| filename.trim_end_matches(".xlsx").to_owned());
    let result = ws
        .app
        .import_trip_xlsx(&ws.workspace_id, &ws.caller.user_id, bytes, fallback_title)
        .await?;
    Ok(created(&result))
}

async fn read_xlsx_form(
    multipart: &mut Multipart,
    max_file_bytes: u64,
) -> Result<(String, Vec<u8>, Option<String>), AppError> {
    let mut file_part: Option<(String, Vec<u8>)> = None;
    let mut title: Option<String> = None;
    let mut seen = 0_usize;
    while let Some(field) =
        tokio::time::timeout(crate::app::PART_IDLE_TIMEOUT, multipart.next_field())
            .await
            .map_err(|_| AppError::bad_request("the upload timed out waiting for data"))?
            .map_err(|err| AppError::bad_request(err.to_string()))?
    {
        seen += 1;
        if seen > MAX_IMPORT_FIELDS {
            return Err(AppError::bad_request("too many multipart form fields"));
        }
        match field.name() {
            Some(IMPORT_FILE_FIELD) => {
                if file_part.is_some() {
                    return Err(AppError::bad_request(
                        "the form carries more than one `file` part",
                    )
                    .with_parameter(IMPORT_FILE_FIELD));
                }
                let Some(filename) = field.file_name().map(str::to_owned) else {
                    return Err(AppError::bad_request("missing `file` upload part")
                        .with_parameter(IMPORT_FILE_FIELD));
                };
                if let Err(unfit) = check_file_name(&filename) {
                    return Err(AppError::bad_request(format_args!(
                        "the file name of `file` {unfit}"
                    ))
                    .with_parameter(IMPORT_FILE_FIELD));
                }
                let bytes = read_bounded_bytes(field, max_file_bytes).await?;
                file_part = Some((filename, bytes));
            }
            Some("title") => {
                let raw = read_bounded_bytes(
                    field,
                    u64::try_from(MAX_IMPORT_TITLE_BYTES).unwrap_or(1024),
                )
                .await?;
                title = Some(String::from_utf8(raw).map_err(|_| {
                    AppError::bad_request("`title` must be valid UTF-8").with_field("title")
                })?);
            }
            _ => {
                let _ = read_bounded_bytes(field, 1024).await?;
            }
        }
    }
    let Some((filename, bytes)) = file_part else {
        return Err(
            AppError::bad_request("missing `file` upload part").with_parameter(IMPORT_FILE_FIELD)
        );
    };
    Ok((filename, bytes, title))
}

async fn read_bounded_bytes(mut field: Field<'_>, max_bytes: u64) -> Result<Vec<u8>, AppError> {
    let mut out = Vec::new();
    let mut received = 0_u64;
    while let Some(chunk) = tokio::time::timeout(crate::app::PART_IDLE_TIMEOUT, field.chunk())
        .await
        .map_err(|_| AppError::bad_request("the upload timed out waiting for data"))?
        .map_err(|_| AppError::bad_request("the upload field could not be read"))?
    {
        received = received.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
        if received > max_bytes {
            return Err(AppError::payload_too_large(max_bytes).with_reason(Reason::FileTooLarge));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}
