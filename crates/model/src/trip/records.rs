//! Stored domain records and closed enums for a Trip container.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Error returned when parsing an invalid wire/database string for a Trip enum.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{value:?} is not a valid {kind}")]
pub struct ParseTripEnumError {
    /// Name of the enum being parsed.
    pub kind: &'static str,
    /// The unrecognized input string.
    pub value: String,
}

macro_rules! trip_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident ($kind_name:literal) {
            $(
                $(#[$vmeta:meta])*
                $variant:ident => $wire:literal,
            )+
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $(
                $(#[$vmeta])*
                $variant,
            )+
        }

        impl $name {
            /// Every variant in contract order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// Wire and database text representation.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $wire,)+
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl FromStr for $name {
            type Err = ParseTripEnumError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                match text {
                    $($wire => Ok(Self::$variant),)+
                    other => Err(ParseTripEnumError {
                        kind: $kind_name,
                        value: other.to_owned(),
                    }),
                }
            }
        }
    };
}

trip_enum! {
    /// Mode of transport for the leg leading into a trip stop.
    #[derive(Default)]
    pub enum TripTransitMode ("trip transit mode") {
        /// Private or rental car.
        Drive => "drive",
        /// Walking leg.
        Walk => "walk",
        /// Public transit (train, subway, bus).
        Transit => "transit",
        /// Commercial or charter flight.
        Flight => "flight",
        /// Boat or ferry crossing.
        Ferry => "ferry",
        /// No transit leg (first stop of day or same venue).
        #[default]
        None => "none",
    }
}

trip_enum! {
    /// Category of a Plan B / candidate place in the trip wishlist.
    #[derive(Default)]
    pub enum TripWishlistCategory ("trip wishlist category") {
        /// Restaurant or dining spot.
        Restaurant => "restaurant",
        /// Sightseeing attraction or park.
        Attraction => "attraction",
        /// Rainy-day or indoor fallback option.
        IndoorBackup => "indoor_backup",
        /// Cafe or bakery.
        Cafe => "cafe",
        /// Uncategorized candidate place.
        #[default]
        Other => "other",
    }
}

trip_enum! {
    /// Kind of reservation or voucher ticket stored on Tab 2.
    #[derive(Default)]
    pub enum TripBookingKind ("trip booking kind") {
        /// Flight ticket or itinerary.
        Flight => "flight",
        /// Rental car reservation.
        RentalCar => "rental_car",
        /// Hotel, Airbnb, or lodge reservation.
        #[default]
        Lodging => "lodging",
        /// Rail pass, ferry ticket, or attraction pass.
        TransitOrPass => "transit_or_pass",
    }
}

trip_enum! {
    /// Spending category for a trip expense on Tab 3.
    #[derive(Default)]
    pub enum TripExpenseCategory ("trip expense category") {
        /// Accommodation and lodging.
        Lodging => "lodging",
        /// Flights, fuel, parking, transit, rental cars.
        Transport => "transport",
        /// Meals, groceries, cafes.
        Food => "food",
        /// Museum, park, and tour tickets.
        Tickets => "tickets",
        /// Souvenirs and supplies.
        Shopping => "shopping",
        /// Travel insurance and visas.
        Insurance => "insurance",
        /// Miscellaneous trip spending.
        #[default]
        Other => "other",
    }
}

trip_enum! {
    /// How an expense is divided across travelers.
    #[derive(Default)]
    pub enum TripExpenseSplitMode ("trip expense split mode") {
        /// Divided equally among all travelers active on `expenseDate`.
        #[default]
        AllActiveOnDate => "all_active_on_date",
        /// Divided equally among the explicitly listed `splits` travelers.
        EqualSelected => "equal_selected",
        /// Divided by explicit minor-unit `shareMinor` entries in `splits`.
        ExactAmounts => "exact_amounts",
    }
}

trip_enum! {
    /// Whether a packing checklist item is shared by the group or personal.
    #[derive(Default)]
    pub enum TripPackingScope ("trip packing scope") {
        /// Shared group gear.
        #[default]
        Shared => "shared",
        /// Individual personal packing item.
        Personal => "personal",
    }
}

/// Trip-wide settings (`trip_settings`), one row per Trip container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripSettings {
    /// Trip container identifier.
    pub container_id: String,
    /// Optional trip start date (`YYYY-MM-DD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    /// Optional trip end date (`YYYY-MM-DD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    /// Home / settlement currency code (e.g. `"KRW"`).
    pub home_currency: String,
    /// Default spending currency code for new expenses (e.g. `"USD"`).
    pub default_trip_currency: String,
    /// Map of currency code -> 1 unit of that currency in home major units (e.g. `{"USD": 1380.0}`).
    pub exchange_rates: BTreeMap<String, f64>,
    /// Ordered list of trip principles / ground rules shown at the top of the trip.
    pub principles: Vec<String>,
    /// Whether external Google Maps API proxy calls are permitted for this trip.
    /// Defaults to `false` in `OrgKind::Personal` and `true` in `OrgKind::Shared`.
    pub allow_external_geo: bool,
    /// When `true`, public links omit Tab 3 expenses, settlement details, and bookings' costs.
    pub share_hide_expenses: bool,
    /// When `true` (the default), public links redact booking codes, confirmation numbers,
    /// rooms, baggage and guest notes, private notes, and emergency contact details.
    pub share_hide_sensitive_notes: bool,
    /// Last modification time in milliseconds since the Unix epoch.
    pub updated_at: i64,
}

impl Default for TripSettings {
    fn default() -> Self {
        Self {
            container_id: String::new(),
            start_date: None,
            end_date: None,
            home_currency: "KRW".to_owned(),
            default_trip_currency: "USD".to_owned(),
            exchange_rates: BTreeMap::new(),
            principles: Vec::new(),
            allow_external_geo: false,
            share_hide_expenses: false,
            share_hide_sensitive_notes: true,
            updated_at: 0,
        }
    }
}

/// One traveler participating in all or part of a trip (`trip_travelers`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripTraveler {
    /// Traveler identifier.
    pub id: String,
    /// Owning trip container identifier.
    pub container_id: String,
    /// Display order (ascending).
    pub sort_order: i32,
    /// Display name (used in expenses, tasks, and packing assignments).
    pub name: String,
    /// Optional linked fvoci user identifier; omitted on public links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    /// Optional role label (e.g. `"driver"`, `"organizer"`, `"companion"`).
    pub role: String,
    /// Optional first active date (`YYYY-MM-DD`) for mid-trip joiners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_from: Option<String>,
    /// Optional last active date (`YYYY-MM-DD`) for early departures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_until: Option<String>,
    /// Creation time in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Last modification time in milliseconds since the Unix epoch.
    pub updated_at: i64,
}

/// One itinerary stop on Tab 1 (`trip_stops`), separating place stay from incoming transit leg.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripStop {
    /// Stop identifier.
    pub id: String,
    /// Owning trip container identifier.
    pub container_id: String,
    /// Calendar day (`YYYY-MM-DD`).
    pub day_date: String,
    /// Position within `dayDate` (ascending).
    pub sort_order: i32,
    /// Short card title.
    pub title: String,
    /// Place or venue name.
    pub place_name: String,
    /// Optional direct map URL (Google/Apple Maps).
    pub maps_url: String,
    /// Local arrival time (`HH:MM`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrive_time: Option<String>,
    /// Local departure time (`HH:MM`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depart_time: Option<String>,
    /// Stay duration in minutes (computed from `arriveTime`..`departTime` when both present).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stay_minutes: Option<i32>,
    /// Venue opening hours note (e.g. `"09:00-18:00"`).
    pub open_hours: String,
    /// Optional reservation time (`HH:MM`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reservation_time: Option<String>,
    /// Mode of travel for the leg into this stop.
    pub transit_mode: TripTransitMode,
    /// Pure transit duration in minutes for the incoming leg.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transit_minutes: Option<i32>,
    /// Incoming leg distance in kilometers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_km: Option<f64>,
    /// Short human-readable route label (e.g. `"I-40 W via Williams"`).
    pub route_text: String,
    /// Optional directions link for the incoming leg.
    pub transit_maps_url: String,
    /// Optional encoded road polyline from Google Routes API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_polyline: Option<String>,
    /// WGS84 latitude (`-90..=90`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    /// WGS84 longitude (`-180..=180`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lng: Option<f64>,
    /// Normalized address text.
    pub formatted_address: String,
    /// Optional Google Place ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_place_id: Option<String>,
    /// Optional ISO 3166-1 alpha-2 country code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country_code: Option<String>,
    /// Optional IANA time zone (e.g. `"America/Phoenix"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iana_tz: Option<String>,
    /// Optional elevation in meters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevation_m: Option<i32>,
    /// Parking details shown in the stop drawer.
    pub parking: String,
    /// Meal / restaurant note.
    pub meal_note: String,
    /// Tips / caution note.
    pub tips_note: String,
    /// Fuel / charging station note.
    pub gas_note: String,
    /// Weather expectation note.
    pub weather_note: String,
    /// Optional weather forecast URL.
    pub weather_url: String,
    /// Attached container file IDs (`containers/{id}/files`).
    pub file_ids: Vec<String>,
    /// Computed shortfall in minutes when `prev.departTime + transitMinutes > arriveTime`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transit_conflict_minutes: Option<i32>,
    /// Computed warning when `arriveTime` misses `reservationTime` or falls outside `openHours`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours_or_reservation_warning: Option<String>,
    /// Creation time in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Last modification time in milliseconds since the Unix epoch.
    pub updated_at: i64,
}

/// One candidate or Plan B place stored in the trip wishlist (`trip_wishlist`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripWishlistItem {
    /// Wishlist item identifier.
    pub id: String,
    /// Owning trip container identifier.
    pub container_id: String,
    /// Candidate category (`restaurant`, `attraction`, `indoor_backup`, `cafe`, `other`).
    pub category: TripWishlistCategory,
    /// Region or city grouping label.
    pub region: String,
    /// Place title.
    pub title: String,
    /// Optional Maps URL.
    pub maps_url: String,
    /// Optional WGS84 latitude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    /// Optional WGS84 longitude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lng: Option<f64>,
    /// Optional formatted postal address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formatted_address: Option<String>,
    /// Optional Google Place ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_place_id: Option<String>,
    /// Optional ISO 3166-1 alpha-2 country code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country_code: Option<String>,
    /// Notes explaining why this backup option is useful.
    pub notes: String,
    /// Sort order (ascending).
    pub sort_order: i32,
    /// Creation time in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Last modification time in milliseconds since the Unix epoch.
    pub updated_at: i64,
}

/// One reservation or voucher ticket on Tab 2 (`trip_bookings`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripBooking {
    /// Booking identifier.
    pub id: String,
    /// Owning trip container identifier.
    pub container_id: String,
    /// Kind of reservation (`flight`, `rental_car`, `lodging`, `transit_or_pass`).
    pub booking_kind: TripBookingKind,
    /// Airline, hotel, rental company, or pass provider.
    pub provider: String,
    /// Flight number, car class, or pass code.
    pub code_or_flight_no: String,
    /// Booking confirmation / PNR code.
    pub confirmation_no: String,
    /// Start date or ISO datetime text (`YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`).
    pub start_at: String,
    /// End date or ISO datetime text.
    pub end_at: String,
    /// Departure airport, pickup branch, or region.
    pub origin_or_region: String,
    /// Arrival airport, dropoff branch, or hotel address.
    pub destination_or_address: String,
    /// Optional WGS84 latitude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    /// Optional WGS84 longitude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lng: Option<f64>,
    /// Optional Google Place ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_place_id: Option<String>,
    /// Optional ISO 3166-1 alpha-2 country code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country_code: Option<String>,
    /// Terminal, gate, room type, or seat note.
    pub terminal_or_room: String,
    /// Baggage allowance or pickup counter instructions.
    pub baggage_note: String,
    /// Listed guests or authorized drivers.
    pub guests_or_drivers: String,
    /// Optional total cost in minor currency units (e.g. cents for USD, won for KRW).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_cost_minor: Option<i64>,
    /// Currency code of `totalCostMinor` (e.g. `"USD"`, `"KRW"`).
    pub currency: String,
    /// Optional free-cancellation deadline (`YYYY-MM-DD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_cancel_until: Option<String>,
    /// Cancellation and change policy details.
    pub policy_note: String,
    /// Attached voucher file IDs (`containers/{id}/files`).
    pub file_ids: Vec<String>,
    /// Sort order (ascending).
    pub sort_order: i32,
    /// Creation time in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Last modification time in milliseconds since the Unix epoch.
    pub updated_at: i64,
}

/// One explicit split participant on an expense (`trip_expense_splits`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripExpenseSplit {
    /// Traveler identifier.
    pub traveler_id: String,
    /// Explicit share in the expense's minor units (used by `exact_amounts`).
    pub share_minor: i64,
    /// Optional integer weight (defaults to 1).
    pub weight: i32,
}

/// One trip expense on Tab 3 (`trip_expenses`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripExpense {
    /// Expense identifier.
    pub id: String,
    /// Owning trip container identifier.
    pub container_id: String,
    /// Calendar date of the expense (`YYYY-MM-DD`).
    pub expense_date: String,
    /// Spending category.
    pub category: TripExpenseCategory,
    /// Expense description.
    pub title: String,
    /// Traveler who paid; `None` if unassigned or deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid_by_traveler_id: Option<String>,
    /// Expense total in minor currency units (`>= 0`).
    pub amount_minor: i64,
    /// ISO 4217 currency code (e.g. `"USD"`, `"KRW"`).
    pub currency: String,
    /// How the expense is divided among travelers.
    pub split_mode: TripExpenseSplitMode,
    /// Explicit split entries (required for `equal_selected` and `exact_amounts`).
    pub splits: Vec<TripExpenseSplit>,
    /// Additional expense note.
    pub notes: String,
    /// Attached receipt file IDs (`containers/{id}/files`).
    pub file_ids: Vec<String>,
    /// Creation time in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Last modification time in milliseconds since the Unix epoch.
    pub updated_at: i64,
}

/// One pre-departure task on Tab 4 (`trip_tasks`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripTask {
    /// Task identifier.
    pub id: String,
    /// Owning trip container identifier.
    pub container_id: String,
    /// Task title (e.g. `"Apply for ESTA"`).
    pub title: String,
    /// Grouping label (e.g. `"documents"`, `"booking"`, `"insurance"`).
    pub category: String,
    /// Optional due date (`YYYY-MM-DD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    /// Optional assigned traveler identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_traveler_id: Option<String>,
    /// Whether the task is completed.
    pub done: bool,
    /// Optional notes.
    pub notes: String,
    /// Sort order (ascending).
    pub sort_order: i32,
    /// Creation time in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Last modification time in milliseconds since the Unix epoch.
    pub updated_at: i64,
}

/// One packing checklist item on Tab 4 (`trip_packing_items`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripPackingItem {
    /// Packing item identifier.
    pub id: String,
    /// Owning trip container identifier.
    pub container_id: String,
    /// Item name (e.g. `"Universal power adapter"`).
    pub title: String,
    /// Category (e.g. `"electronics"`, `"clothing"`, `"medicine"`).
    pub category: String,
    /// Shared group gear vs personal checklist item.
    pub scope: TripPackingScope,
    /// Optional assigned traveler identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_traveler_id: Option<String>,
    /// Quantity to pack (`>= 1`).
    pub quantity: i32,
    /// Whether the item is packed.
    pub packed: bool,
    /// Optional notes.
    pub notes: String,
    /// Sort order (ascending).
    pub sort_order: i32,
    /// Creation time in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Last modification time in milliseconds since the Unix epoch.
    pub updated_at: i64,
}

/// One emergency or trip contact on Tab 4 (`trip_contacts`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripContact {
    /// Contact identifier.
    pub id: String,
    /// Owning trip container identifier.
    pub container_id: String,
    /// Contact or embassy / insurance / hotel desk name.
    pub name: String,
    /// Role or category label (e.g. `"Embassy"`, `"Roadside Assistance"`).
    pub role_or_label: String,
    /// Phone number text.
    pub phone: String,
    /// Email address text.
    pub email: String,
    /// Street address or office location.
    pub address: String,
    /// Additional notes.
    pub notes: String,
    /// Flags contacts that still need to be filled in before departure.
    pub needs_input: bool,
    /// Sort order (ascending).
    pub sort_order: i32,
    /// Creation time in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Last modification time in milliseconds since the Unix epoch.
    pub updated_at: i64,
}
