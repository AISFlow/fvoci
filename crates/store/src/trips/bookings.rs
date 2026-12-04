//! Dedicated booking & voucher tickets (`trip_bookings`, Tab 2).

use fvoci_model::{
    NewTripBooking, RefusalReason, Refusals, TripBooking, TripBookingKind, TripBookingPatch,
    TripList, new_id,
};

use super::guards::{Attach, ensure_room, put_record_files};
use super::{lock_trip_container, parse_string_vec, require_trip_container, to_i32};
use crate::Store;
use crate::db::{FromRow, Id, Param, Row, Scope, Time};
use crate::error::StoreError;

const BOOKING_COLUMNS: &str = "id, container_id, booking_kind, provider, code_or_flight_no, \
    confirmation_no, start_at, end_at, origin_or_region, destination_or_address, lat, lng, \
    google_place_id, country_code, terminal_or_room, baggage_note, guests_or_drivers, \
    total_cost_minor, currency, free_cancel_until, policy_note, file_ids_json, sort_order, \
    created_at, updated_at";

struct BookingRow(TripBooking);

impl FromRow for BookingRow {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        let kind_str = row.text(2)?;
        let booking_kind: TripBookingKind = kind_str.parse().map_err(|_| StoreError::Corrupt {
            column: "booking_kind",
            reason: format!("unknown booking_kind: {kind_str}"),
        })?;
        Ok(Self(TripBooking {
            id: row.id(0)?,
            container_id: row.id(1)?,
            booking_kind,
            provider: row.text(3)?,
            code_or_flight_no: row.text(4)?,
            confirmation_no: row.text(5)?,
            start_at: row.text(6)?,
            end_at: row.text(7)?,
            origin_or_region: row.text(8)?,
            destination_or_address: row.text(9)?,
            lat: row.opt_float(10)?,
            lng: row.opt_float(11)?,
            google_place_id: row.opt_text(12)?,
            country_code: row.opt_text(13)?,
            terminal_or_room: row.text(14)?,
            baggage_note: row.text(15)?,
            guests_or_drivers: row.text(16)?,
            total_cost_minor: row.opt_int(17)?,
            currency: row.text(18)?,
            free_cancel_until: row.opt_text(19)?,
            policy_note: row.text(20)?,
            file_ids: parse_string_vec(row, 21, "file_ids_json")?,
            sort_order: to_i32(row.int(22)?, "sort_order")?,
            created_at: row.time(23)?,
            updated_at: row.time(24)?,
        }))
    }
}

pub(super) async fn read_bookings(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<Vec<TripBooking>, StoreError> {
    let mut sql = scope.sql([
        "SELECT ",
        BOOKING_COLUMNS,
        " FROM trip_bookings WHERE container_id = ",
    ]);
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" ORDER BY start_at ASC, sort_order ASC, id ASC");
    let rows: Vec<BookingRow> = scope.all(sql).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

pub(super) async fn insert_booking_row(
    scope: &mut Scope<'_>,
    b: &TripBooking,
) -> Result<TripBooking, StoreError> {
    let mut sql = scope.sql([
        "INSERT INTO trip_bookings (org_id, ",
        BOOKING_COLUMNS,
        ") VALUES (",
    ]);
    sql.bind(scope.org()?)
        .push_bind(", ", Id(&b.id))
        .push_bind(", ", Id(&b.container_id))
        .push_bind(", ", b.booking_kind.as_str())
        .push_bind(", ", &b.provider)
        .push_bind(", ", &b.code_or_flight_no)
        .push_bind(", ", &b.confirmation_no)
        .push_bind(", ", &b.start_at)
        .push_bind(", ", &b.end_at)
        .push_bind(", ", &b.origin_or_region)
        .push_bind(", ", &b.destination_or_address)
        .push_bind(", ", Param::OptFloat(b.lat))
        .push_bind(", ", Param::OptFloat(b.lng))
        .push_bind(", ", Param::OptText(b.google_place_id.clone()))
        .push_bind(", ", Param::OptText(b.country_code.clone()))
        .push_bind(", ", &b.terminal_or_room)
        .push_bind(", ", &b.baggage_note)
        .push_bind(", ", &b.guests_or_drivers)
        .push_bind(", ", Param::OptInt(b.total_cost_minor))
        .push_bind(", ", &b.currency)
        .push_bind(", ", Param::OptText(b.free_cancel_until.clone()))
        .push_bind(", ", &b.policy_note)
        .push_bind(", ", Param::jsonb(&b.file_ids)?)
        .push_bind(", ", i64::from(b.sort_order))
        .push_bind(", ", Time(b.created_at))
        .push_bind(", ", Time(b.updated_at))
        .push(") RETURNING ")
        .push(BOOKING_COLUMNS);
    let stored: BookingRow = scope
        .first(sql)
        .await?
        .ok_or_else(|| StoreError::not_found("booking"))?;
    Ok(stored.0)
}

async fn next_booking_sort_order(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<i32, StoreError> {
    let mut sql = scope.sql(
        "SELECT CAST(COALESCE(MAX(sort_order), -10) AS BIGINT) FROM trip_bookings \
         WHERE container_id = ",
    );
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?);
    let max_val: i64 = scope.first(sql).await?.unwrap_or(-10);
    to_i32(max_val.saturating_add(10), "sort_order")
}

fn apply_booking_patch(current: &mut TripBooking, patch: &TripBookingPatch) {
    if let Some(v) = patch.booking_kind {
        current.booking_kind = v;
    }
    if let Some(v) = &patch.provider {
        v.trim().clone_into(&mut current.provider);
    }
    if let Some(v) = &patch.code_or_flight_no {
        current.code_or_flight_no.clone_from(v);
    }
    if let Some(v) = &patch.confirmation_no {
        current.confirmation_no.clone_from(v);
    }
    if let Some(v) = &patch.start_at {
        current.start_at.clone_from(v);
    }
    if let Some(v) = &patch.end_at {
        current.end_at.clone_from(v);
    }
    if let Some(v) = &patch.origin_or_region {
        current.origin_or_region.clone_from(v);
    }
    if let Some(v) = &patch.destination_or_address {
        current.destination_or_address.clone_from(v);
    }
    if let Some(v) = patch.lat {
        current.lat = v;
    }
    if let Some(v) = patch.lng {
        current.lng = v;
    }
    if let Some(v) = &patch.google_place_id {
        current.google_place_id.clone_from(v);
    }
    if let Some(v) = &patch.country_code {
        current.country_code.clone_from(v);
    }
    if let Some(v) = &patch.terminal_or_room {
        current.terminal_or_room.clone_from(v);
    }
    if let Some(v) = &patch.baggage_note {
        current.baggage_note.clone_from(v);
    }
    if let Some(v) = &patch.guests_or_drivers {
        current.guests_or_drivers.clone_from(v);
    }
    if let Some(v) = patch.total_cost_minor {
        current.total_cost_minor = v;
    }
    if let Some(v) = &patch.currency {
        current.currency = v.trim().to_ascii_uppercase();
    }
    if let Some(v) = &patch.free_cancel_until {
        current.free_cancel_until.clone_from(v);
    }
    if let Some(v) = &patch.policy_note {
        current.policy_note.clone_from(v);
    }
    if let Some(v) = &patch.file_ids {
        current.file_ids.clone_from(v);
    }
    if let Some(v) = patch.sort_order {
        current.sort_order = v;
    }
}

impl Store {
    /// Lists all bookings of a `Trip` ordered by `(start_at, sort_order, id)`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`.
    pub async fn list_trip_bookings(
        &self,
        container_id: &str,
    ) -> Result<Vec<TripBooking>, StoreError> {
        self.with_conn(async |scope| {
            require_trip_container(scope, container_id).await?;
            read_bookings(scope, container_id).await
        })
        .await
    }

    /// Creates a new booking ticket on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn create_trip_booking(
        &self,
        container_id: &str,
        input: &NewTripBooking,
    ) -> Result<TripBooking, StoreError> {
        input.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            ensure_room(scope, container_id, TripList::Bookings).await?;
            let sort_order = match input.sort_order {
                Some(order) => order,
                None => next_booking_sort_order(scope, container_id).await?,
            };
            let now = scope.now_millis();
            let booking = TripBooking {
                id: new_id(),
                container_id: container_id.to_owned(),
                booking_kind: input.booking_kind,
                provider: input.provider.trim().to_owned(),
                code_or_flight_no: input.code_or_flight_no.clone(),
                confirmation_no: input.confirmation_no.clone(),
                start_at: input.start_at.clone(),
                end_at: input.end_at.clone(),
                origin_or_region: input.origin_or_region.clone(),
                destination_or_address: input.destination_or_address.clone(),
                lat: input.lat,
                lng: input.lng,
                google_place_id: input.google_place_id.clone(),
                country_code: input.country_code.clone(),
                terminal_or_room: input.terminal_or_room.clone(),
                baggage_note: input.baggage_note.clone(),
                guests_or_drivers: input.guests_or_drivers.clone(),
                total_cost_minor: input.total_cost_minor,
                currency: input.currency.trim().to_ascii_uppercase(),
                free_cancel_until: input.free_cancel_until.clone(),
                policy_note: input.policy_note.clone(),
                file_ids: input.file_ids.clone(),
                sort_order,
                created_at: now,
                updated_at: now,
            };
            let stored = insert_booking_row(scope, &booking).await?;
            put_record_files(
                scope,
                container_id,
                &stored.id,
                &stored.file_ids,
                Attach::Checked,
            )
            .await?;
            Ok(stored)
        })
        .await
    }

    /// Patches an existing booking on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or booking is missing, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn patch_trip_booking(
        &self,
        container_id: &str,
        booking_id: &str,
        patch: &TripBookingPatch,
    ) -> Result<TripBooking, StoreError> {
        patch.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sel = scope.sql([
                "SELECT ",
                BOOKING_COLUMNS,
                " FROM trip_bookings WHERE id = ",
            ]);
            sel.bind(Id(booking_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            let Some(BookingRow(mut current)) = scope.first(sel).await? else {
                return Err(StoreError::not_found("booking"));
            };
            apply_booking_patch(&mut current, patch);
            if current.lat.is_some() != current.lng.is_some() {
                let mut refused = Refusals::new();
                refused.refuse(
                    "lat",
                    RefusalReason::Required,
                    "lat and lng must be provided together or both cleared",
                );
                return Err(StoreError::Refused(refused));
            }
            let now = scope.now_millis();
            let stored = update_booking_row(scope, &current, now).await?;
            if patch.file_ids.is_some() {
                put_record_files(
                    scope,
                    container_id,
                    booking_id,
                    &stored.file_ids,
                    Attach::Checked,
                )
                .await?;
            }
            Ok(stored)
        })
        .await
    }

    /// Deletes a booking from a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or booking is missing.
    pub async fn delete_trip_booking(
        &self,
        container_id: &str,
        booking_id: &str,
    ) -> Result<(), StoreError> {
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sql = scope.sql("DELETE FROM trip_bookings WHERE id = ");
            sql.bind(Id(booking_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found("booking"));
            }
            put_record_files(scope, container_id, booking_id, &[], Attach::Checked).await
        })
        .await
    }
}

async fn update_booking_row(
    scope: &mut Scope<'_>,
    b: &TripBooking,
    now: i64,
) -> Result<TripBooking, StoreError> {
    let mut upd = scope.sql("UPDATE trip_bookings SET booking_kind = ");
    upd.bind(b.booking_kind.as_str())
        .push_bind(", provider = ", &b.provider)
        .push_bind(", code_or_flight_no = ", &b.code_or_flight_no)
        .push_bind(", confirmation_no = ", &b.confirmation_no)
        .push_bind(", start_at = ", &b.start_at)
        .push_bind(", end_at = ", &b.end_at)
        .push_bind(", origin_or_region = ", &b.origin_or_region)
        .push_bind(", destination_or_address = ", &b.destination_or_address)
        .push_bind(", lat = ", Param::OptFloat(b.lat))
        .push_bind(", lng = ", Param::OptFloat(b.lng))
        .push_bind(
            ", google_place_id = ",
            Param::OptText(b.google_place_id.clone()),
        )
        .push_bind(", country_code = ", Param::OptText(b.country_code.clone()))
        .push_bind(", terminal_or_room = ", &b.terminal_or_room)
        .push_bind(", baggage_note = ", &b.baggage_note)
        .push_bind(", guests_or_drivers = ", &b.guests_or_drivers)
        .push_bind(", total_cost_minor = ", Param::OptInt(b.total_cost_minor))
        .push_bind(", currency = ", &b.currency)
        .push_bind(
            ", free_cancel_until = ",
            Param::OptText(b.free_cancel_until.clone()),
        )
        .push_bind(", policy_note = ", &b.policy_note)
        .push_bind(", file_ids_json = ", Param::jsonb(&b.file_ids)?)
        .push_bind(", sort_order = ", i64::from(b.sort_order))
        .push_bind(", updated_at = ", Time(now))
        .push_bind(" WHERE id = ", Id(&b.id))
        .push_bind(" AND container_id = ", Id(&b.container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" RETURNING ")
        .push(BOOKING_COLUMNS);
    let stored: BookingRow = scope
        .first(upd)
        .await?
        .ok_or_else(|| StoreError::not_found("booking"))?;
    Ok(stored.0)
}
