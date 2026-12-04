//! Application-layer operations for `ContainerKind::Trip`:
//! full 4-tab snapshots, public-link sanitized views, CRUD across all tabs,
//! ripple day-shift, Plan B promote/demote, and `OrgKind::Shared`-only WebSocket broadcast.

mod tabs;

use fvoci_model::{
    Container, ContainerKind, NewTripStop, NewTripTraveler, NewTripWishlistItem,
    SharedTripSnapshot, TripBooking, TripContact, TripDayShiftRequest, TripDayShiftResult,
    TripExpense, TripPackingItem, TripSettings, TripSettingsUpdate, TripSnapshot, TripStop,
    TripStopDemoteRequest, TripStopPatch, TripTask, TripTraveler, TripTravelerPatch,
    TripWishlistItem, TripWishlistItemPatch, TripWishlistPromoteRequest, WorkspaceRole,
    build_trip_days_and_enrich_stops, compute_trip_settlement,
};

use super::App;
use crate::error::{AppError, OrMissing as _};
use crate::permissions::ContainerPermission;

/// Denial text for reading a trip container.
const READ_DENIED: &str = "access denied to trip";
/// Denial text for modifying a trip container's tabs or settings.
const EDIT_DENIED: &str = "access denied to edit trip";

/// Puts trips in the order [`App::list_trips`] lists them: `(createdAt DESC, id ASC)`.
pub(super) fn newest_trip_first(trips: &mut [Container]) {
    trips.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
}

impl App {
    /// Lists the `ContainerKind::Trip` containers `user_id` reads in `workspace_id` as `role`,
    /// ordered by `(createdAt DESC, id ASC)`: those it is on and, unless it is a guest, the
    /// open ones, read as every other kind is ([`App::readable_workspace_containers`]).
    ///
    /// # Errors
    ///
    /// Returns the store's error if listing fails.
    pub async fn list_trips(
        &self,
        user_id: &str,
        workspace_id: &str,
        role: WorkspaceRole,
    ) -> Result<Vec<Container>, AppError> {
        let mut trips: Vec<Container> = self
            .readable_workspace_containers(user_id, workspace_id, role)
            .await?
            .into_iter()
            .filter(|c| c.kind == ContainerKind::Trip)
            .collect();
        newest_trip_first(&mut trips);
        Ok(trips)
    }

    /// Returns the full computed 4-tab snapshot for `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 if `user_id` cannot view the trip, or store errors.
    pub async fn trip_snapshot(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<TripSnapshot, AppError> {
        let on = self.reach(user_id, container_id).await?;
        let container = on.require(ContainerPermission::View, READ_DENIED)?.clone();
        let mut raw = self.store().get_trip_raw_data(container_id).await?;
        let days = build_trip_days_and_enrich_stops(
            raw.settings.start_date.as_deref(),
            &mut raw.stops,
            &raw.bookings,
        );
        let settlement = compute_trip_settlement(&raw.settings, &raw.travelers, &raw.expenses);
        let geo_status = self.trip_geo_status(&raw.settings).await?;
        Ok(TripSnapshot {
            container,
            settings: raw.settings,
            travelers: raw.travelers,
            days,
            stops: raw.stops,
            wishlist: raw.wishlist,
            bookings: raw.bookings,
            expenses: raw.expenses,
            settlement,
            tasks: raw.tasks,
            packing_items: raw.packing_items,
            contacts: raw.contacts,
            geo_status,
        })
    }

    /// Returns a sanitized read-only 4-tab snapshot for a verified public link (`GET /shared/{id}/trip`).
    ///
    /// Never calls external Google Maps APIs, strips all user identifiers, and enforces
    /// `settings.shareHideExpenses` and `settings.shareHideSensitiveNotes`.
    ///
    /// # Errors
    ///
    /// Returns 404 if `container_id` is not a live `Trip`, or store errors.
    pub async fn shared_trip_snapshot(
        &self,
        container_id: &str,
    ) -> Result<SharedTripSnapshot, AppError> {
        let mut container = self
            .store()
            .get_container(container_id)
            .await
            .or_missing("trip")?;
        if container.kind != ContainerKind::Trip {
            return Err(AppError::not_found("trip"));
        }
        container.workspace_id.clear();
        container.created_by.clear();
        container.modified_by.clear();

        let mut raw = self.store().get_trip_raw_data(container_id).await?;
        let days = build_trip_days_and_enrich_stops(
            raw.settings.start_date.as_deref(),
            &mut raw.stops,
            &raw.bookings,
        );
        for traveler in &mut raw.travelers {
            traveler.user_id = None;
        }
        let (expenses, settlement) = if raw.settings.share_hide_expenses {
            // What a booking cost is spending too.
            for booking in &mut raw.bookings {
                booking.total_cost_minor = None;
                booking.currency.clear();
            }
            (Vec::new(), None)
        } else {
            let summary = compute_trip_settlement(&raw.settings, &raw.travelers, &raw.expenses);
            (raw.expenses, Some(summary))
        };
        let mut expenses = expenses;
        if raw.settings.share_hide_sensitive_notes {
            redact_sensitive_notes(
                &mut raw.stops,
                &mut raw.wishlist,
                &mut raw.bookings,
                &mut expenses,
                &mut raw.tasks,
                &mut raw.packing_items,
                &mut raw.contacts,
            );
        }
        Ok(SharedTripSnapshot {
            container,
            settings: raw.settings,
            travelers: raw.travelers,
            days,
            stops: raw.stops,
            wishlist: raw.wishlist,
            bookings: raw.bookings,
            expenses,
            settlement,
            tasks: raw.tasks,
            packing_items: raw.packing_items,
            contacts: raw.contacts,
        })
    }

    /// Broadcasts `tripChanged` to workspace listeners ONLY when the handle belongs to a
    /// shared organization (`OrgKind::Shared`); personal spaces never broadcast.
    async fn notify_trip_changed(
        &self,
        workspace_id: &str,
        container_id: &str,
        area: &'static str,
    ) {
        let is_personal = match self.store().is_own_space().await {
            Ok(personal) => personal,
            Err(error) => {
                tracing::debug!(%error, "could not check org kind before trip broadcast");
                return;
            }
        };
        if is_personal {
            return;
        }
        let app = self.clone();
        let workspace_id = workspace_id.to_owned();
        let container_id = container_id.to_owned();
        self.spawn_background(async move {
            app.ws()
                .broadcast_trip_change(&workspace_id, &container_id, area)
                .await;
        });
    }

    /// Verifies `permission` on `container_id` and returns its `workspace_id`.
    async fn require_trip(
        &self,
        container_id: &str,
        user_id: &str,
        permission: ContainerPermission,
        denial: &str,
    ) -> Result<String, AppError> {
        let on = self.reach(user_id, container_id).await?;
        let container = on.require(permission, denial)?;
        Ok(container.workspace_id.clone())
    }

    /// Updates `trip_settings` for `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid settings, 403/404 on access denial, or store errors.
    pub async fn put_trip_settings(
        &self,
        container_id: &str,
        user_id: &str,
        update: &TripSettingsUpdate,
    ) -> Result<TripSettings, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let saved = self.store().put_trip_settings(container_id, update).await?;
        self.notify_trip_changed(&ws, container_id, "settings")
            .await;
        Ok(saved)
    }

    /// Lists travelers of `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on access denial, or store errors.
    pub async fn list_trip_travelers(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<Vec<TripTraveler>, AppError> {
        self.require_trip(
            container_id,
            user_id,
            ContainerPermission::View,
            READ_DENIED,
        )
        .await?;
        Ok(self.store().list_trip_travelers(container_id).await?)
    }

    /// Adds a traveler to `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid input, 403/404 on access denial, or store errors.
    pub async fn create_trip_traveler(
        &self,
        container_id: &str,
        user_id: &str,
        input: &NewTripTraveler,
    ) -> Result<TripTraveler, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let saved = self
            .store()
            .create_trip_traveler(container_id, input)
            .await?;
        self.notify_trip_changed(&ws, container_id, "travelers")
            .await;
        Ok(saved)
    }

    /// Updates a traveler of `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid patch, 403/404 on denial or missing traveler, or store errors.
    pub async fn patch_trip_traveler(
        &self,
        container_id: &str,
        traveler_id: &str,
        user_id: &str,
        patch: &TripTravelerPatch,
    ) -> Result<TripTraveler, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let saved = self
            .store()
            .patch_trip_traveler(container_id, traveler_id, patch)
            .await?;
        self.notify_trip_changed(&ws, container_id, "travelers")
            .await;
        Ok(saved)
    }

    /// Deletes a traveler of `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on denial or missing traveler, or store errors.
    pub async fn delete_trip_traveler(
        &self,
        container_id: &str,
        traveler_id: &str,
        user_id: &str,
    ) -> Result<(), AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        self.store()
            .delete_trip_traveler(container_id, traveler_id)
            .await?;
        self.notify_trip_changed(&ws, container_id, "travelers")
            .await;
        Ok(())
    }

    /// Lists stops of `container_id` with conflict and stay metadata computed.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on access denial, or store errors.
    pub async fn list_trip_stops(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<Vec<TripStop>, AppError> {
        self.require_trip(
            container_id,
            user_id,
            ContainerPermission::View,
            READ_DENIED,
        )
        .await?;
        let settings = self.store().get_trip_settings(container_id).await?;
        let mut stops = self.store().list_trip_stops(container_id).await?;
        let bookings = self.store().list_trip_bookings(container_id).await?;
        let _ =
            build_trip_days_and_enrich_stops(settings.start_date.as_deref(), &mut stops, &bookings);
        Ok(stops)
    }

    /// Creates a new itinerary stop on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid input, 403/404 on access denial, or store errors.
    pub async fn create_trip_stop(
        &self,
        container_id: &str,
        user_id: &str,
        input: &NewTripStop,
    ) -> Result<TripStop, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let saved = self.store().create_trip_stop(container_id, input).await?;
        self.notify_trip_changed(&ws, container_id, "stops").await;
        Ok(saved)
    }

    /// Patches an existing itinerary stop on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid patch, 403/404 on denial or missing stop, or store errors.
    pub async fn patch_trip_stop(
        &self,
        container_id: &str,
        stop_id: &str,
        user_id: &str,
        patch: &TripStopPatch,
    ) -> Result<TripStop, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let saved = self
            .store()
            .patch_trip_stop(container_id, stop_id, patch)
            .await?;
        self.notify_trip_changed(&ws, container_id, "stops").await;
        Ok(saved)
    }

    /// Deletes an itinerary stop on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on denial or missing stop, or store errors.
    pub async fn delete_trip_stop(
        &self,
        container_id: &str,
        stop_id: &str,
        user_id: &str,
    ) -> Result<(), AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        self.store().delete_trip_stop(container_id, stop_id).await?;
        self.notify_trip_changed(&ws, container_id, "stops").await;
        Ok(())
    }

    /// Atomically ripple-shifts stops on `day_date` from `request.from_stop_id` onward.
    ///
    /// # Errors
    ///
    /// Returns 400 if any stop would cross midnight or `day_date` is invalid, 403/404 if
    /// denied or `from_stop_id` is absent, or store errors.
    pub async fn shift_trip_day(
        &self,
        container_id: &str,
        day_date: &str,
        user_id: &str,
        request: &TripDayShiftRequest,
    ) -> Result<TripDayShiftResult, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let result = self
            .store()
            .shift_trip_day(container_id, day_date, request)
            .await?;
        self.notify_trip_changed(&ws, container_id, "stops").await;
        Ok(result)
    }

    /// Moves an itinerary stop into the Plan B wishlist atomically.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on denial or missing stop, or store errors.
    pub async fn demote_trip_stop(
        &self,
        container_id: &str,
        stop_id: &str,
        user_id: &str,
        request: &TripStopDemoteRequest,
    ) -> Result<TripWishlistItem, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let item = self
            .store()
            .demote_trip_stop(container_id, stop_id, request)
            .await?;
        self.notify_trip_changed(&ws, container_id, "stops").await;
        Ok(item)
    }

    /// Lists Plan B wishlist items of `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on access denial, or store errors.
    pub async fn list_trip_wishlist(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<Vec<TripWishlistItem>, AppError> {
        self.require_trip(
            container_id,
            user_id,
            ContainerPermission::View,
            READ_DENIED,
        )
        .await?;
        Ok(self.store().list_trip_wishlist(container_id).await?)
    }

    /// Creates a new Plan B wishlist item on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid input, 403/404 on access denial, or store errors.
    pub async fn create_trip_wishlist_item(
        &self,
        container_id: &str,
        user_id: &str,
        input: &NewTripWishlistItem,
    ) -> Result<TripWishlistItem, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let saved = self
            .store()
            .create_trip_wishlist_item(container_id, input)
            .await?;
        self.notify_trip_changed(&ws, container_id, "wishlist")
            .await;
        Ok(saved)
    }

    /// Patches a Plan B wishlist item on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid patch, 403/404 on denial or missing item, or store errors.
    pub async fn patch_trip_wishlist_item(
        &self,
        container_id: &str,
        item_id: &str,
        user_id: &str,
        patch: &TripWishlistItemPatch,
    ) -> Result<TripWishlistItem, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let saved = self
            .store()
            .patch_trip_wishlist_item(container_id, item_id, patch)
            .await?;
        self.notify_trip_changed(&ws, container_id, "wishlist")
            .await;
        Ok(saved)
    }

    /// Deletes a Plan B wishlist item on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on denial or missing item, or store errors.
    pub async fn delete_trip_wishlist_item(
        &self,
        container_id: &str,
        item_id: &str,
        user_id: &str,
    ) -> Result<(), AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        self.store()
            .delete_trip_wishlist_item(container_id, item_id)
            .await?;
        self.notify_trip_changed(&ws, container_id, "wishlist")
            .await;
        Ok(())
    }

    /// Promotes a Plan B wishlist item into a scheduled stop atomically.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid schedule fields, 403/404 on denial or missing item, or store errors.
    pub async fn promote_trip_wishlist_item(
        &self,
        container_id: &str,
        item_id: &str,
        user_id: &str,
        request: &TripWishlistPromoteRequest,
    ) -> Result<TripStop, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let stop = self
            .store()
            .promote_trip_wishlist_item(container_id, item_id, request)
            .await?;
        self.notify_trip_changed(&ws, container_id, "stops").await;
        Ok(stop)
    }
}

/// Strips private notes, booking codes, confirmation numbers, rooms, baggage and guest
/// notes, and contact details when `trip_settings.share_hide_sensitive_notes` is enabled
/// on a public link (the default).
fn redact_sensitive_notes(
    stops: &mut [TripStop],
    wishlist: &mut [TripWishlistItem],
    bookings: &mut [TripBooking],
    expenses: &mut [TripExpense],
    tasks: &mut [TripTask],
    packing_items: &mut [TripPackingItem],
    contacts: &mut [TripContact],
) {
    for stop in stops {
        stop.parking.clear();
        stop.meal_note.clear();
        stop.tips_note.clear();
        stop.gas_note.clear();
        stop.weather_note.clear();
        stop.file_ids.clear();
    }
    for item in wishlist {
        item.notes.clear();
    }
    for booking in bookings {
        booking.code_or_flight_no.clear();
        booking.terminal_or_room.clear();
        booking.baggage_note.clear();
        booking.confirmation_no.clear();
        booking.policy_note.clear();
        booking.guests_or_drivers.clear();
        booking.file_ids.clear();
    }
    for expense in expenses {
        expense.notes.clear();
        expense.file_ids.clear();
    }
    for task in tasks {
        task.notes.clear();
    }
    for item in packing_items {
        item.notes.clear();
    }
    for contact in contacts {
        contact.phone.clear();
        contact.email.clear();
        contact.address.clear();
        contact.notes.clear();
    }
}
