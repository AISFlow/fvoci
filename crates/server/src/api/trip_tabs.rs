//! HTTP routes for Trip Tabs 2, 3, and 4:
//! - Tab 2: Bookings (`/bookings`)
//! - Tab 3: Multi-currency Expenses (`/expenses`) & Settlement (`/settlement`)
//! - Tab 4: Pre-departure Tasks (`/tasks`), Packing (`/packing`), Emergency Contacts (`/contacts`)

use axum::body::Bytes;
use axum::extract::Path;
use fvoci_model::{
    NewTripBooking, NewTripContact, NewTripExpense, NewTripPackingItem, NewTripTask, TripBooking,
    TripBookingPatch, TripContact, TripContactPatch, TripExpense, TripExpensePatch,
    TripPackingItem, TripPackingItemPatch, TripSettlementSummary, TripTask, TripTaskPatch,
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::contract::params::{
    MemberWorkspaceId, TripBookingId, TripContactId, TripExpenseId, TripId, TripPackingItemId,
    TripTaskId,
};
use super::contract::tag;
use super::workspace::InTrip;
use super::{ApiResult, created, decode_object, json_response, no_content};
use crate::app::App;

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(
            handle_list_trip_bookings,
            handle_create_trip_booking
        ))
        .routes(routes!(
            handle_patch_trip_booking,
            handle_delete_trip_booking
        ))
        .routes(routes!(
            handle_list_trip_expenses,
            handle_create_trip_expense
        ))
        .routes(routes!(
            handle_patch_trip_expense,
            handle_delete_trip_expense
        ))
        .routes(routes!(handle_get_trip_settlement))
        .routes(routes!(handle_list_trip_tasks, handle_create_trip_task))
        .routes(routes!(handle_patch_trip_task, handle_delete_trip_task))
        .routes(routes!(
            handle_list_trip_packing_items,
            handle_create_trip_packing_item
        ))
        .routes(routes!(
            handle_patch_trip_packing_item,
            handle_delete_trip_packing_item
        ))
        .routes(routes!(
            handle_list_trip_contacts,
            handle_create_trip_contact
        ))
        .routes(routes!(
            handle_patch_trip_contact,
            handle_delete_trip_contact
        ))
}

/// List trip bookings
///
/// Returns reservations and vouchers ordered by `startAt` ascending, then `sortOrder`, then `id`.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/bookings",
    operation_id = "listTripBookings",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "Trip bookings.", body = Vec<TripBooking>)),
)]
async fn handle_list_trip_bookings(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let list = ws
        .app
        .list_trip_bookings(&trip_id, &ws.caller.user_id)
        .await?;
    Ok(json_response(&list))
}

/// Create a trip booking
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/bookings",
    operation_id = "createTripBooking",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = NewTripBooking,
    responses((status = 201, description = "Created booking.", body = TripBooking)),
)]
async fn handle_create_trip_booking(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let input: NewTripBooking = decode_object(&body)?;
    let saved = ws
        .app
        .create_trip_booking(&trip_id, &ws.caller.user_id, &input)
        .await?;
    Ok(created(&saved))
}

/// Update a trip booking
#[utoipa::path(
    patch,
    path = "/w/{workspaceId}/trips/{tripId}/bookings/{bookingId}",
    operation_id = "patchTripBooking",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripBookingId),
    request_body = TripBookingPatch,
    responses((status = 200, description = "Updated booking.", body = TripBooking)),
)]
async fn handle_patch_trip_booking(
    InTrip(ws): InTrip,
    Path((_, trip_id, booking_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let patch: TripBookingPatch = decode_object(&body)?;
    let saved = ws
        .app
        .patch_trip_booking(&trip_id, &booking_id, &ws.caller.user_id, &patch)
        .await?;
    Ok(json_response(&saved))
}

/// Delete a trip booking
#[utoipa::path(
    delete,
    path = "/w/{workspaceId}/trips/{tripId}/bookings/{bookingId}",
    operation_id = "deleteTripBooking",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripBookingId),
    responses((status = 204, description = "Booking deleted.")),
)]
async fn handle_delete_trip_booking(
    InTrip(ws): InTrip,
    Path((_, trip_id, booking_id)): Path<(String, String, String)>,
) -> ApiResult {
    ws.app
        .delete_trip_booking(&trip_id, &booking_id, &ws.caller.user_id)
        .await?;
    Ok(no_content())
}

/// List trip expenses
///
/// Returns multi-currency expenses with split entries ordered by `expenseDate` ascending,
/// then `createdAt`, then `id`.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/expenses",
    operation_id = "listTripExpenses",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "Trip expenses.", body = Vec<TripExpense>)),
)]
async fn handle_list_trip_expenses(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let list = ws
        .app
        .list_trip_expenses(&trip_id, &ws.caller.user_id)
        .await?;
    Ok(json_response(&list))
}

/// Create a trip expense
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/expenses",
    operation_id = "createTripExpense",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = NewTripExpense,
    responses((status = 201, description = "Created expense.", body = TripExpense)),
)]
async fn handle_create_trip_expense(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let input: NewTripExpense = decode_object(&body)?;
    let saved = ws
        .app
        .create_trip_expense(&trip_id, &ws.caller.user_id, &input)
        .await?;
    Ok(created(&saved))
}

/// Update a trip expense
///
/// The shares are checked against the amount and the split mode when the patch names
/// `amountMinor`, `splitMode` or `splits` (400 if they do not fit); a patch of the other
/// fields leaves them as they are, so an expense whose sharer was deleted stays editable.
#[utoipa::path(
    patch,
    path = "/w/{workspaceId}/trips/{tripId}/expenses/{expenseId}",
    operation_id = "patchTripExpense",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripExpenseId),
    request_body = TripExpensePatch,
    responses((status = 200, description = "Updated expense.", body = TripExpense)),
)]
async fn handle_patch_trip_expense(
    InTrip(ws): InTrip,
    Path((_, trip_id, expense_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let patch: TripExpensePatch = decode_object(&body)?;
    let saved = ws
        .app
        .patch_trip_expense(&trip_id, &expense_id, &ws.caller.user_id, &patch)
        .await?;
    Ok(json_response(&saved))
}

/// Delete a trip expense
#[utoipa::path(
    delete,
    path = "/w/{workspaceId}/trips/{tripId}/expenses/{expenseId}",
    operation_id = "deleteTripExpense",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripExpenseId),
    responses((status = 204, description = "Expense deleted.")),
)]
async fn handle_delete_trip_expense(
    InTrip(ws): InTrip,
    Path((_, trip_id, expense_id)): Path<(String, String, String)>,
) -> ApiResult {
    ws.app
        .delete_trip_expense(&trip_id, &expense_id, &ws.caller.user_id)
        .await?;
    Ok(no_content())
}

/// Compute multi-currency settlement summary
///
/// Aggregates totals by currency, category, and date (accounting for date-active traveler
/// headcount changes) in integer minor units with zero rounding drift, and produces a
/// minimal directed transfer plan.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/settlement",
    operation_id = "getTripSettlement",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "Computed settlement summary.", body = TripSettlementSummary)),
)]
async fn handle_get_trip_settlement(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let summary = ws.app.trip_settlement(&trip_id, &ws.caller.user_id).await?;
    Ok(json_response(&summary))
}

/// List pre-departure trip tasks
///
/// Returns preparation tasks ordered by `done` ascending, then `sortOrder`, then `id`.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/tasks",
    operation_id = "listTripTasks",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "Pre-departure tasks.", body = Vec<TripTask>)),
)]
async fn handle_list_trip_tasks(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let list = ws.app.list_trip_tasks(&trip_id, &ws.caller.user_id).await?;
    Ok(json_response(&list))
}

/// Create a pre-departure trip task
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/tasks",
    operation_id = "createTripTask",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = NewTripTask,
    responses((status = 201, description = "Created task.", body = TripTask)),
)]
async fn handle_create_trip_task(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let input: NewTripTask = decode_object(&body)?;
    let saved = ws
        .app
        .create_trip_task(&trip_id, &ws.caller.user_id, &input)
        .await?;
    Ok(created(&saved))
}

/// Update a pre-departure trip task
#[utoipa::path(
    patch,
    path = "/w/{workspaceId}/trips/{tripId}/tasks/{taskId}",
    operation_id = "patchTripTask",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripTaskId),
    request_body = TripTaskPatch,
    responses((status = 200, description = "Updated task.", body = TripTask)),
)]
async fn handle_patch_trip_task(
    InTrip(ws): InTrip,
    Path((_, trip_id, task_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let patch: TripTaskPatch = decode_object(&body)?;
    let saved = ws
        .app
        .patch_trip_task(&trip_id, &task_id, &ws.caller.user_id, &patch)
        .await?;
    Ok(json_response(&saved))
}

/// Delete a pre-departure trip task
#[utoipa::path(
    delete,
    path = "/w/{workspaceId}/trips/{tripId}/tasks/{taskId}",
    operation_id = "deleteTripTask",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripTaskId),
    responses((status = 204, description = "Task deleted.")),
)]
async fn handle_delete_trip_task(
    InTrip(ws): InTrip,
    Path((_, trip_id, task_id)): Path<(String, String, String)>,
) -> ApiResult {
    ws.app
        .delete_trip_task(&trip_id, &task_id, &ws.caller.user_id)
        .await?;
    Ok(no_content())
}

/// List trip packing checklist items
///
/// Returns packing items ordered by `scope` ascending, then `sortOrder`, then `id`.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/packing",
    operation_id = "listTripPackingItems",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "Packing checklist items.", body = Vec<TripPackingItem>)),
)]
async fn handle_list_trip_packing_items(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let list = ws
        .app
        .list_trip_packing_items(&trip_id, &ws.caller.user_id)
        .await?;
    Ok(json_response(&list))
}

/// Create a trip packing item
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/packing",
    operation_id = "createTripPackingItem",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = NewTripPackingItem,
    responses((status = 201, description = "Created packing item.", body = TripPackingItem)),
)]
async fn handle_create_trip_packing_item(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let input: NewTripPackingItem = decode_object(&body)?;
    let saved = ws
        .app
        .create_trip_packing_item(&trip_id, &ws.caller.user_id, &input)
        .await?;
    Ok(created(&saved))
}

/// Update a trip packing item
#[utoipa::path(
    patch,
    path = "/w/{workspaceId}/trips/{tripId}/packing/{itemId}",
    operation_id = "patchTripPackingItem",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripPackingItemId),
    request_body = TripPackingItemPatch,
    responses((status = 200, description = "Updated packing item.", body = TripPackingItem)),
)]
async fn handle_patch_trip_packing_item(
    InTrip(ws): InTrip,
    Path((_, trip_id, item_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let patch: TripPackingItemPatch = decode_object(&body)?;
    let saved = ws
        .app
        .patch_trip_packing_item(&trip_id, &item_id, &ws.caller.user_id, &patch)
        .await?;
    Ok(json_response(&saved))
}

/// Delete a trip packing item
#[utoipa::path(
    delete,
    path = "/w/{workspaceId}/trips/{tripId}/packing/{itemId}",
    operation_id = "deleteTripPackingItem",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripPackingItemId),
    responses((status = 204, description = "Packing item deleted.")),
)]
async fn handle_delete_trip_packing_item(
    InTrip(ws): InTrip,
    Path((_, trip_id, item_id)): Path<(String, String, String)>,
) -> ApiResult {
    ws.app
        .delete_trip_packing_item(&trip_id, &item_id, &ws.caller.user_id)
        .await?;
    Ok(no_content())
}

/// List trip emergency contacts
///
/// Returns emergency contacts ordered by `needsInput` descending, then `sortOrder`, then `id`.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/trips/{tripId}/contacts",
    operation_id = "listTripContacts",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    responses((status = 200, description = "Emergency contacts.", body = Vec<TripContact>)),
)]
async fn handle_list_trip_contacts(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
) -> ApiResult {
    let list = ws
        .app
        .list_trip_contacts(&trip_id, &ws.caller.user_id)
        .await?;
    Ok(json_response(&list))
}

/// Create a trip emergency contact
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/trips/{tripId}/contacts",
    operation_id = "createTripContact",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId),
    request_body = NewTripContact,
    responses((status = 201, description = "Created contact.", body = TripContact)),
)]
async fn handle_create_trip_contact(
    InTrip(ws): InTrip,
    Path((_, trip_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult {
    let input: NewTripContact = decode_object(&body)?;
    let saved = ws
        .app
        .create_trip_contact(&trip_id, &ws.caller.user_id, &input)
        .await?;
    Ok(created(&saved))
}

/// Update a trip emergency contact
#[utoipa::path(
    patch,
    path = "/w/{workspaceId}/trips/{tripId}/contacts/{contactId}",
    operation_id = "patchTripContact",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripContactId),
    request_body = TripContactPatch,
    responses((status = 200, description = "Updated contact.", body = TripContact)),
)]
async fn handle_patch_trip_contact(
    InTrip(ws): InTrip,
    Path((_, trip_id, contact_id)): Path<(String, String, String)>,
    body: Bytes,
) -> ApiResult {
    let patch: TripContactPatch = decode_object(&body)?;
    let saved = ws
        .app
        .patch_trip_contact(&trip_id, &contact_id, &ws.caller.user_id, &patch)
        .await?;
    Ok(json_response(&saved))
}

/// Delete a trip emergency contact
#[utoipa::path(
    delete,
    path = "/w/{workspaceId}/trips/{tripId}/contacts/{contactId}",
    operation_id = "deleteTripContact",
    tag = tag::TRIPS,
    params(MemberWorkspaceId, TripId, TripContactId),
    responses((status = 204, description = "Contact deleted.")),
)]
async fn handle_delete_trip_contact(
    InTrip(ws): InTrip,
    Path((_, trip_id, contact_id)): Path<(String, String, String)>,
) -> ApiResult {
    ws.app
        .delete_trip_contact(&trip_id, &contact_id, &ws.caller.user_id)
        .await?;
    Ok(no_content())
}
