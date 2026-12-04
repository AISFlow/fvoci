//! Application-layer operations for Trip Tabs 2, 3, and 4:
//! bookings, multi-currency expenses, settlement summary, pre-departure tasks,
//! packing checklist items, and emergency contacts.

use fvoci_model::{
    NewTripBooking, NewTripContact, NewTripExpense, NewTripPackingItem, NewTripTask, TripBooking,
    TripBookingPatch, TripContact, TripContactPatch, TripExpense, TripExpensePatch,
    TripPackingItem, TripPackingItemPatch, TripSettlementSummary, TripTask, TripTaskPatch,
    compute_trip_settlement,
};

use super::{EDIT_DENIED, READ_DENIED};
use crate::app::App;
use crate::error::AppError;
use crate::permissions::ContainerPermission;

impl App {
    /// Lists bookings of `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on access denial, or store errors.
    pub async fn list_trip_bookings(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<Vec<TripBooking>, AppError> {
        self.require_trip(
            container_id,
            user_id,
            ContainerPermission::View,
            READ_DENIED,
        )
        .await?;
        Ok(self.store().list_trip_bookings(container_id).await?)
    }

    /// Creates a booking on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid input, 403/404 on access denial, or store errors.
    pub async fn create_trip_booking(
        &self,
        container_id: &str,
        user_id: &str,
        input: &NewTripBooking,
    ) -> Result<TripBooking, AppError> {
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
            .create_trip_booking(container_id, input)
            .await?;
        self.notify_trip_changed(&ws, container_id, "bookings")
            .await;
        Ok(saved)
    }

    /// Patches a booking on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid patch, 403/404 on denial or missing booking, or store errors.
    pub async fn patch_trip_booking(
        &self,
        container_id: &str,
        booking_id: &str,
        user_id: &str,
        patch: &TripBookingPatch,
    ) -> Result<TripBooking, AppError> {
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
            .patch_trip_booking(container_id, booking_id, patch)
            .await?;
        self.notify_trip_changed(&ws, container_id, "bookings")
            .await;
        Ok(saved)
    }

    /// Deletes a booking on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on denial or missing booking, or store errors.
    pub async fn delete_trip_booking(
        &self,
        container_id: &str,
        booking_id: &str,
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
            .delete_trip_booking(container_id, booking_id)
            .await?;
        self.notify_trip_changed(&ws, container_id, "bookings")
            .await;
        Ok(())
    }

    /// Lists expenses of `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on access denial, or store errors.
    pub async fn list_trip_expenses(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<Vec<TripExpense>, AppError> {
        self.require_trip(
            container_id,
            user_id,
            ContainerPermission::View,
            READ_DENIED,
        )
        .await?;
        Ok(self.store().list_trip_expenses(container_id).await?)
    }

    /// Creates an expense and its splits on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid input, 403/404 on access denial, or store errors.
    pub async fn create_trip_expense(
        &self,
        container_id: &str,
        user_id: &str,
        input: &NewTripExpense,
    ) -> Result<TripExpense, AppError> {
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
            .create_trip_expense(container_id, input)
            .await?;
        self.notify_trip_changed(&ws, container_id, "expenses")
            .await;
        Ok(saved)
    }

    /// Patches an expense and (optionally) its splits on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid patch, 403/404 on denial or missing expense, or store errors.
    pub async fn patch_trip_expense(
        &self,
        container_id: &str,
        expense_id: &str,
        user_id: &str,
        patch: &TripExpensePatch,
    ) -> Result<TripExpense, AppError> {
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
            .patch_trip_expense(container_id, expense_id, patch)
            .await?;
        self.notify_trip_changed(&ws, container_id, "expenses")
            .await;
        Ok(saved)
    }

    /// Deletes an expense on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on denial or missing expense, or store errors.
    pub async fn delete_trip_expense(
        &self,
        container_id: &str,
        expense_id: &str,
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
            .delete_trip_expense(container_id, expense_id)
            .await?;
        self.notify_trip_changed(&ws, container_id, "expenses")
            .await;
        Ok(())
    }

    /// Computes multi-currency totals and minimal settlement transfers for `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on access denial, or store errors.
    pub async fn trip_settlement(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<TripSettlementSummary, AppError> {
        self.require_trip(
            container_id,
            user_id,
            ContainerPermission::View,
            READ_DENIED,
        )
        .await?;
        let settings = self.store().get_trip_settings(container_id).await?;
        let travelers = self.store().list_trip_travelers(container_id).await?;
        let expenses = self.store().list_trip_expenses(container_id).await?;
        Ok(compute_trip_settlement(&settings, &travelers, &expenses))
    }

    /// Lists pre-departure tasks of `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on access denial, or store errors.
    pub async fn list_trip_tasks(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<Vec<TripTask>, AppError> {
        self.require_trip(
            container_id,
            user_id,
            ContainerPermission::View,
            READ_DENIED,
        )
        .await?;
        Ok(self.store().list_trip_tasks(container_id).await?)
    }

    /// Creates a pre-departure task on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid input, 403/404 on access denial, or store errors.
    pub async fn create_trip_task(
        &self,
        container_id: &str,
        user_id: &str,
        input: &NewTripTask,
    ) -> Result<TripTask, AppError> {
        let ws = self
            .require_trip(
                container_id,
                user_id,
                ContainerPermission::ManageCards,
                EDIT_DENIED,
            )
            .await?;
        let saved = self.store().create_trip_task(container_id, input).await?;
        self.notify_trip_changed(&ws, container_id, "prep").await;
        Ok(saved)
    }

    /// Patches a pre-departure task on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid patch, 403/404 on denial or missing task, or store errors.
    pub async fn patch_trip_task(
        &self,
        container_id: &str,
        task_id: &str,
        user_id: &str,
        patch: &TripTaskPatch,
    ) -> Result<TripTask, AppError> {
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
            .patch_trip_task(container_id, task_id, patch)
            .await?;
        self.notify_trip_changed(&ws, container_id, "prep").await;
        Ok(saved)
    }

    /// Deletes a pre-departure task on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on denial or missing task, or store errors.
    pub async fn delete_trip_task(
        &self,
        container_id: &str,
        task_id: &str,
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
        self.store().delete_trip_task(container_id, task_id).await?;
        self.notify_trip_changed(&ws, container_id, "prep").await;
        Ok(())
    }

    /// Lists packing checklist items of `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on access denial, or store errors.
    pub async fn list_trip_packing_items(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<Vec<TripPackingItem>, AppError> {
        self.require_trip(
            container_id,
            user_id,
            ContainerPermission::View,
            READ_DENIED,
        )
        .await?;
        Ok(self.store().list_trip_packing_items(container_id).await?)
    }

    /// Creates a packing item on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid input, 403/404 on access denial, or store errors.
    pub async fn create_trip_packing_item(
        &self,
        container_id: &str,
        user_id: &str,
        input: &NewTripPackingItem,
    ) -> Result<TripPackingItem, AppError> {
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
            .create_trip_packing_item(container_id, input)
            .await?;
        self.notify_trip_changed(&ws, container_id, "prep").await;
        Ok(saved)
    }

    /// Patches a packing item on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid patch, 403/404 on denial or missing item, or store errors.
    pub async fn patch_trip_packing_item(
        &self,
        container_id: &str,
        item_id: &str,
        user_id: &str,
        patch: &TripPackingItemPatch,
    ) -> Result<TripPackingItem, AppError> {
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
            .patch_trip_packing_item(container_id, item_id, patch)
            .await?;
        self.notify_trip_changed(&ws, container_id, "prep").await;
        Ok(saved)
    }

    /// Deletes a packing item on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on denial or missing item, or store errors.
    pub async fn delete_trip_packing_item(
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
            .delete_trip_packing_item(container_id, item_id)
            .await?;
        self.notify_trip_changed(&ws, container_id, "prep").await;
        Ok(())
    }

    /// Lists emergency contacts of `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on access denial, or store errors.
    pub async fn list_trip_contacts(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<Vec<TripContact>, AppError> {
        self.require_trip(
            container_id,
            user_id,
            ContainerPermission::View,
            READ_DENIED,
        )
        .await?;
        Ok(self.store().list_trip_contacts(container_id).await?)
    }

    /// Creates an emergency contact on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid input, 403/404 on access denial, or store errors.
    pub async fn create_trip_contact(
        &self,
        container_id: &str,
        user_id: &str,
        input: &NewTripContact,
    ) -> Result<TripContact, AppError> {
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
            .create_trip_contact(container_id, input)
            .await?;
        self.notify_trip_changed(&ws, container_id, "prep").await;
        Ok(saved)
    }

    /// Patches an emergency contact on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 400 on invalid patch, 403/404 on denial or missing contact, or store errors.
    pub async fn patch_trip_contact(
        &self,
        container_id: &str,
        contact_id: &str,
        user_id: &str,
        patch: &TripContactPatch,
    ) -> Result<TripContact, AppError> {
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
            .patch_trip_contact(container_id, contact_id, patch)
            .await?;
        self.notify_trip_changed(&ws, container_id, "prep").await;
        Ok(saved)
    }

    /// Deletes an emergency contact on `container_id`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 on denial or missing contact, or store errors.
    pub async fn delete_trip_contact(
        &self,
        container_id: &str,
        contact_id: &str,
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
            .delete_trip_contact(container_id, contact_id)
            .await?;
        self.notify_trip_changed(&ws, container_id, "prep").await;
        Ok(())
    }
}
