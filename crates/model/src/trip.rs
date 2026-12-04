//! Wire types for the 4-tab Trip container (`ContainerKind::Trip`): settings, travelers,
//! itinerary stops, Plan B wishlist, bookings, multi-currency expenses, tasks, packing
//! checklists, emergency contacts, and snapshots.

mod inputs;
mod prep_inputs;
mod records;
mod snapshot;
mod tab_inputs;
mod validation;
mod wishlist_inputs;

pub use inputs::{
    NewTripStop, NewTripTraveler, TripDayShiftRequest, TripDayShiftResult, TripSettingsUpdate,
    TripStopPatch, TripTravelerPatch,
};
pub use prep_inputs::{
    NewTripContact, NewTripPackingItem, NewTripTask, TripContactPatch, TripPackingItemPatch,
    TripTaskPatch,
};
pub use records::{
    ParseTripEnumError, TripBooking, TripBookingKind, TripContact, TripExpense,
    TripExpenseCategory, TripExpenseSplit, TripExpenseSplitMode, TripPackingItem, TripPackingScope,
    TripSettings, TripStop, TripTask, TripTransitMode, TripTraveler, TripWishlistCategory,
    TripWishlistItem,
};
pub use snapshot::{SharedTripSnapshot, TripImportCounts, TripImportResult, TripSnapshot};
pub use tab_inputs::{
    NewTripBooking, NewTripExpense, TripBookingPatch, TripExpensePatch, TripExpenseSplitInput,
    validate_expense_splits,
};
pub use validation::{
    TRIP_MAX_AMOUNT_MINOR, TRIP_MAX_CURRENCY_CHARS, TRIP_MAX_FILE_IDS, TRIP_MAX_NOTE_CHARS,
    TRIP_MAX_POLYLINE_CHARS, TRIP_MAX_PRINCIPLES, TRIP_MAX_SHORT_CHARS, TRIP_MAX_SORT_ORDER,
    TRIP_MAX_SPLITS_PER_EXPENSE, TRIP_MAX_TITLE_CHARS, TRIP_MAX_URL_CHARS, TripList,
    is_trip_date_time, is_web_url,
};
pub use wishlist_inputs::{
    NewTripWishlistItem, TripStopDemoteRequest, TripWishlistItemPatch, TripWishlistPromoteRequest,
};
