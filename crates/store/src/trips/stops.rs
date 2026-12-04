//! Itinerary stops (`trip_stops`) and the atomic day ripple shift.

use fvoci_model::{
    NewTripStop, RefusalReason, Refusals, TripDayShiftRequest, TripDayShiftResult, TripList,
    TripShiftError, TripStop, TripStopPatch, TripTransitMode, compute_stay_minutes,
    is_calendar_date, new_id, parse_location_text, plan_day_shift,
};

use super::guards::{Attach, ensure_room, put_record_files};
use super::{lock_trip_container, parse_string_vec, require_trip_container, to_i32};
use crate::Store;
use crate::db::{FromRow, Id, Param, Row, Scope, Time};
use crate::error::StoreError;

pub(super) const STOP_COLUMNS: &str = "id, container_id, day_date, sort_order, title, place_name, \
    maps_url, arrive_time, depart_time, open_hours, reservation_time, transit_mode, \
    transit_minutes, distance_km, route_text, transit_maps_url, route_polyline, lat, lng, \
    formatted_address, google_place_id, country_code, iana_tz, elevation_m, parking, \
    meal_note, tips_note, gas_note, weather_note, weather_url, file_ids_json, created_at, \
    updated_at";

pub(super) struct StopRow(pub(super) TripStop);

impl FromRow for StopRow {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        let mode_str = row.text(11)?;
        let transit_mode: TripTransitMode = mode_str.parse().map_err(|_| StoreError::Corrupt {
            column: "transit_mode",
            reason: format!("unknown transit_mode: {mode_str}"),
        })?;
        let arrive_time = row.opt_text(7)?;
        let depart_time = row.opt_text(8)?;
        let stay_minutes = compute_stay_minutes(arrive_time.as_deref(), depart_time.as_deref());
        let transit_minutes = row
            .opt_int(12)?
            .map(|v| to_i32(v, "transit_minutes"))
            .transpose()?;
        let elevation_m = row
            .opt_int(23)?
            .map(|v| to_i32(v, "elevation_m"))
            .transpose()?;
        Ok(Self(TripStop {
            id: row.id(0)?,
            container_id: row.id(1)?,
            day_date: row.text(2)?,
            sort_order: to_i32(row.int(3)?, "sort_order")?,
            title: row.text(4)?,
            place_name: row.text(5)?,
            maps_url: row.text(6)?,
            arrive_time,
            depart_time,
            stay_minutes,
            open_hours: row.text(9)?,
            reservation_time: row.opt_text(10)?,
            transit_mode,
            transit_minutes,
            distance_km: row.opt_float(13)?,
            route_text: row.text(14)?,
            transit_maps_url: row.text(15)?,
            route_polyline: row.opt_text(16)?,
            lat: row.opt_float(17)?,
            lng: row.opt_float(18)?,
            formatted_address: row.text(19)?,
            google_place_id: row.opt_text(20)?,
            country_code: row.opt_text(21)?,
            iana_tz: row.opt_text(22)?,
            elevation_m,
            parking: row.text(24)?,
            meal_note: row.text(25)?,
            tips_note: row.text(26)?,
            gas_note: row.text(27)?,
            weather_note: row.text(28)?,
            weather_url: row.text(29)?,
            file_ids: parse_string_vec(row, 30, "file_ids_json")?,
            transit_conflict_minutes: None,
            hours_or_reservation_warning: None,
            created_at: row.time(31)?,
            updated_at: row.time(32)?,
        }))
    }
}

pub(super) async fn read_stops(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<Vec<TripStop>, StoreError> {
    let mut sql = scope.sql([
        "SELECT ",
        STOP_COLUMNS,
        " FROM trip_stops WHERE container_id = ",
    ]);
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" ORDER BY day_date ASC, sort_order ASC, id ASC");
    let rows: Vec<StopRow> = scope.all(sql).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

async fn read_day_stops(
    scope: &mut Scope<'_>,
    container_id: &str,
    day_date: &str,
) -> Result<Vec<TripStop>, StoreError> {
    let mut sql = scope.sql([
        "SELECT ",
        STOP_COLUMNS,
        " FROM trip_stops WHERE container_id = ",
    ]);
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push_bind(" AND day_date = ", day_date)
        .push(" ORDER BY sort_order ASC, id ASC");
    let rows: Vec<StopRow> = scope.all(sql).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

pub(super) async fn next_stop_sort_order(
    scope: &mut Scope<'_>,
    container_id: &str,
    day_date: &str,
) -> Result<i32, StoreError> {
    let mut sql = scope.sql(
        "SELECT CAST(COALESCE(MAX(sort_order), -10) AS BIGINT) FROM trip_stops \
         WHERE container_id = ",
    );
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push_bind(" AND day_date = ", day_date);
    let max_val: i64 = scope.first(sql).await?.unwrap_or(-10);
    to_i32(max_val.saturating_add(10), "sort_order")
}

/// Auto-enriches missing `(lat, lng)` from `maps_url` offline (never makes network requests).
pub(super) fn enrich_coords(
    lat: Option<f64>,
    lng: Option<f64>,
    maps_url: &str,
) -> (Option<f64>, Option<f64>) {
    if lat.is_some() && lng.is_some() {
        return (lat, lng);
    }
    if let Some(parsed) = parse_location_text(maps_url) {
        return (Some(parsed.lat), Some(parsed.lng));
    }
    (lat, lng)
}

pub(super) async fn insert_stop_row(
    scope: &mut Scope<'_>,
    stop: &TripStop,
) -> Result<TripStop, StoreError> {
    let mut sql = scope.sql([
        "INSERT INTO trip_stops (org_id, ",
        STOP_COLUMNS,
        ") VALUES (",
    ]);
    sql.bind(scope.org()?)
        .push_bind(", ", Id(&stop.id))
        .push_bind(", ", Id(&stop.container_id))
        .push_bind(", ", &stop.day_date)
        .push_bind(", ", i64::from(stop.sort_order))
        .push_bind(", ", &stop.title)
        .push_bind(", ", &stop.place_name)
        .push_bind(", ", &stop.maps_url)
        .push_bind(", ", Param::OptText(stop.arrive_time.clone()))
        .push_bind(", ", Param::OptText(stop.depart_time.clone()))
        .push_bind(", ", &stop.open_hours)
        .push_bind(", ", Param::OptText(stop.reservation_time.clone()))
        .push_bind(", ", stop.transit_mode.as_str())
        .push_bind(", ", Param::OptInt(stop.transit_minutes.map(i64::from)))
        .push_bind(", ", Param::OptFloat(stop.distance_km))
        .push_bind(", ", &stop.route_text)
        .push_bind(", ", &stop.transit_maps_url)
        .push_bind(", ", Param::OptText(stop.route_polyline.clone()))
        .push_bind(", ", Param::OptFloat(stop.lat))
        .push_bind(", ", Param::OptFloat(stop.lng))
        .push_bind(", ", &stop.formatted_address)
        .push_bind(", ", Param::OptText(stop.google_place_id.clone()))
        .push_bind(", ", Param::OptText(stop.country_code.clone()))
        .push_bind(", ", Param::OptText(stop.iana_tz.clone()))
        .push_bind(", ", Param::OptInt(stop.elevation_m.map(i64::from)))
        .push_bind(", ", &stop.parking)
        .push_bind(", ", &stop.meal_note)
        .push_bind(", ", &stop.tips_note)
        .push_bind(", ", &stop.gas_note)
        .push_bind(", ", &stop.weather_note)
        .push_bind(", ", &stop.weather_url)
        .push_bind(", ", Param::jsonb(&stop.file_ids)?)
        .push_bind(", ", Time(stop.created_at))
        .push_bind(", ", Time(stop.updated_at))
        .push(") RETURNING ")
        .push(STOP_COLUMNS);
    let stored: StopRow = scope
        .first(sql)
        .await?
        .ok_or_else(|| StoreError::not_found("stop"))?;
    Ok(stored.0)
}

fn apply_stop_patch(current: &mut TripStop, patch: &TripStopPatch) {
    if let Some(day) = &patch.day_date {
        current.day_date.clone_from(day);
    }
    if let Some(order) = patch.sort_order {
        current.sort_order = order;
    }
    if let Some(title) = &patch.title {
        title.trim().clone_into(&mut current.title);
    }
    if let Some(v) = &patch.place_name {
        current.place_name.clone_from(v);
    }
    if let Some(v) = &patch.maps_url {
        current.maps_url.clone_from(v);
    }
    if let Some(v) = &patch.arrive_time {
        current.arrive_time.clone_from(v);
    }
    if let Some(v) = &patch.depart_time {
        current.depart_time.clone_from(v);
    }
    if let Some(v) = &patch.open_hours {
        current.open_hours.clone_from(v);
    }
    if let Some(v) = &patch.reservation_time {
        current.reservation_time.clone_from(v);
    }
    if let Some(v) = patch.transit_mode {
        current.transit_mode = v;
    }
    if let Some(v) = patch.transit_minutes {
        current.transit_minutes = v;
    }
    if let Some(v) = patch.distance_km {
        current.distance_km = v;
    }
    apply_stop_patch_geo_notes(current, patch);
}

fn apply_stop_patch_geo_notes(current: &mut TripStop, patch: &TripStopPatch) {
    if let Some(v) = &patch.route_text {
        current.route_text.clone_from(v);
    }
    if let Some(v) = &patch.transit_maps_url {
        current.transit_maps_url.clone_from(v);
    }
    if let Some(v) = &patch.route_polyline {
        current.route_polyline.clone_from(v);
    }
    if let Some(v) = patch.lat {
        current.lat = v;
    }
    if let Some(v) = patch.lng {
        current.lng = v;
    }
    if let Some(v) = &patch.formatted_address {
        current.formatted_address.clone_from(v);
    }
    if let Some(v) = &patch.google_place_id {
        current.google_place_id.clone_from(v);
    }
    if let Some(v) = &patch.country_code {
        current.country_code.clone_from(v);
    }
    if let Some(v) = &patch.iana_tz {
        current.iana_tz.clone_from(v);
    }
    if let Some(v) = patch.elevation_m {
        current.elevation_m = v;
    }
    if let Some(v) = &patch.parking {
        current.parking.clone_from(v);
    }
    if let Some(v) = &patch.meal_note {
        current.meal_note.clone_from(v);
    }
    if let Some(v) = &patch.tips_note {
        current.tips_note.clone_from(v);
    }
    if let Some(v) = &patch.gas_note {
        current.gas_note.clone_from(v);
    }
    if let Some(v) = &patch.weather_note {
        current.weather_note.clone_from(v);
    }
    if let Some(v) = &patch.weather_url {
        current.weather_url.clone_from(v);
    }
    if let Some(v) = &patch.file_ids {
        current.file_ids.clone_from(v);
    }
}

pub(super) fn check_coord_pair(lat: Option<f64>, lng: Option<f64>) -> Result<(), StoreError> {
    if lat.is_some() != lng.is_some() {
        let mut refused = Refusals::new();
        refused.refuse(
            "lat",
            RefusalReason::Required,
            "lat and lng must be provided together or both cleared",
        );
        return Err(StoreError::Refused(refused));
    }
    Ok(())
}

impl Store {
    /// Lists all stops of a `Trip` ordered by `(day_date, sort_order, id)`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`.
    pub async fn list_trip_stops(&self, container_id: &str) -> Result<Vec<TripStop>, StoreError> {
        self.with_conn(async |scope| {
            require_trip_container(scope, container_id).await?;
            read_stops(scope, container_id).await
        })
        .await
    }

    /// Creates a new itinerary stop on a `Trip`, auto-extracting offline coordinates from
    /// `maps_url` when `lat`/`lng` are omitted.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn create_trip_stop(
        &self,
        container_id: &str,
        input: &NewTripStop,
    ) -> Result<TripStop, StoreError> {
        input.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            ensure_room(scope, container_id, TripList::Stops).await?;
            let sort_order = match input.sort_order {
                Some(order) => order,
                None => next_stop_sort_order(scope, container_id, &input.day_date).await?,
            };
            let (lat, lng) = enrich_coords(input.lat, input.lng, &input.maps_url);
            let now = scope.now_millis();
            let stop = TripStop {
                id: new_id(),
                container_id: container_id.to_owned(),
                day_date: input.day_date.clone(),
                sort_order,
                title: input.title.trim().to_owned(),
                place_name: input.place_name.clone(),
                maps_url: input.maps_url.clone(),
                arrive_time: input.arrive_time.clone(),
                depart_time: input.depart_time.clone(),
                stay_minutes: compute_stay_minutes(
                    input.arrive_time.as_deref(),
                    input.depart_time.as_deref(),
                ),
                open_hours: input.open_hours.clone(),
                reservation_time: input.reservation_time.clone(),
                transit_mode: input.transit_mode,
                transit_minutes: input.transit_minutes,
                distance_km: input.distance_km,
                route_text: input.route_text.clone(),
                transit_maps_url: input.transit_maps_url.clone(),
                route_polyline: input.route_polyline.clone(),
                lat,
                lng,
                formatted_address: input.formatted_address.clone(),
                google_place_id: input.google_place_id.clone(),
                country_code: input.country_code.clone(),
                iana_tz: input.iana_tz.clone(),
                elevation_m: input.elevation_m,
                parking: input.parking.clone(),
                meal_note: input.meal_note.clone(),
                tips_note: input.tips_note.clone(),
                gas_note: input.gas_note.clone(),
                weather_note: input.weather_note.clone(),
                weather_url: input.weather_url.clone(),
                file_ids: input.file_ids.clone(),
                transit_conflict_minutes: None,
                hours_or_reservation_warning: None,
                created_at: now,
                updated_at: now,
            };
            let stored = insert_stop_row(scope, &stop).await?;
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

    /// Patches an existing itinerary stop on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or stop is missing, or
    /// [`StoreError::Refused`] if coordinates or fields are invalid.
    pub async fn patch_trip_stop(
        &self,
        container_id: &str,
        stop_id: &str,
        patch: &TripStopPatch,
    ) -> Result<TripStop, StoreError> {
        patch.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sel = scope.sql(["SELECT ", STOP_COLUMNS, " FROM trip_stops WHERE id = "]);
            sel.bind(Id(stop_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            let Some(StopRow(mut current)) = scope.first(sel).await? else {
                return Err(StoreError::not_found("stop"));
            };
            let maps_updated = patch.maps_url.is_some();
            let coords_touched = patch.lat.is_some() || patch.lng.is_some();
            apply_stop_patch(&mut current, patch);
            if maps_updated && !coords_touched && current.lat.is_none() && current.lng.is_none() {
                let (lat, lng) = enrich_coords(current.lat, current.lng, &current.maps_url);
                current.lat = lat;
                current.lng = lng;
            }
            check_coord_pair(current.lat, current.lng)?;
            let now = scope.now_millis();
            let stored = update_stop_row(scope, &current, now).await?;
            if patch.file_ids.is_some() {
                put_record_files(
                    scope,
                    container_id,
                    stop_id,
                    &stored.file_ids,
                    Attach::Checked,
                )
                .await?;
            }
            Ok(stored)
        })
        .await
    }

    /// Deletes an itinerary stop from a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or stop does not exist.
    pub async fn delete_trip_stop(
        &self,
        container_id: &str,
        stop_id: &str,
    ) -> Result<(), StoreError> {
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sql = scope.sql("DELETE FROM trip_stops WHERE id = ");
            sql.bind(Id(stop_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found("stop"));
            }
            put_record_files(scope, container_id, stop_id, &[], Attach::Checked).await
        })
        .await
    }

    /// Atomically shifts `arrive_time` and `depart_time` of `request.from_stop_id` and all
    /// subsequent stops on `day_date` by `request.delta_minutes`. Rolls back entirely if any
    /// shifted time crosses midnight (`< 00:00` or `>= 24:00`).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or `from_stop_id` on `day_date` is missing,
    /// or [`StoreError::Refused`] if `day_date` is invalid or any stop crosses midnight.
    pub async fn shift_trip_day(
        &self,
        container_id: &str,
        day_date: &str,
        request: &TripDayShiftRequest,
    ) -> Result<TripDayShiftResult, StoreError> {
        if !is_calendar_date(day_date) {
            let mut refused = Refusals::new();
            refused.refuse(
                "dayDate",
                RefusalReason::InvalidFormat,
                "dayDate must be YYYY-MM-DD",
            );
            return Err(StoreError::Refused(refused));
        }
        request.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let stops = read_day_stops(scope, container_id, day_date).await?;
            let plan = plan_day_shift(day_date, &stops, &request.from_stop_id, request.delta_minutes)
                .map_err(|err| match err {
                    TripShiftError::StopNotFound { .. } => StoreError::not_found("stop"),
                    TripShiftError::CrossesMidnight {
                        stop_id,
                        title,
                        delta_minutes,
                    } => {
                        let mut refused = Refusals::new();
                        refused.refuse(
                            "deltaMinutes",
                            RefusalReason::Invalid,
                            format!(
                                "shifting stop {stop_id} ({title}) by {delta_minutes} minutes crosses midnight"
                            ),
                        );
                        StoreError::Refused(refused)
                    }
                })?;
            let now = scope.now_millis();
            for item in &plan {
                let mut upd = scope.sql("UPDATE trip_stops SET arrive_time = ");
                upd.bind(Param::OptText(item.arrive_time.clone()))
                    .push_bind(", depart_time = ", Param::OptText(item.depart_time.clone()))
                    .push_bind(", updated_at = ", Time(now))
                    .push_bind(" WHERE id = ", Id(&item.stop_id))
                    .push_bind(" AND container_id = ", Id(container_id))
                    .push_bind(" AND org_id = ", scope.org()?);
                scope.execute(upd).await?;
            }
            let updated_stops = read_day_stops(scope, container_id, day_date).await?;
            Ok(TripDayShiftResult {
                day_date: day_date.to_owned(),
                shifted_count: plan.len(),
                stops: updated_stops,
            })
        })
        .await
    }
}

async fn update_stop_row(
    scope: &mut Scope<'_>,
    stop: &TripStop,
    now: i64,
) -> Result<TripStop, StoreError> {
    let mut upd = scope.sql("UPDATE trip_stops SET day_date = ");
    upd.bind(&stop.day_date)
        .push_bind(", sort_order = ", i64::from(stop.sort_order))
        .push_bind(", title = ", &stop.title)
        .push_bind(", place_name = ", &stop.place_name)
        .push_bind(", maps_url = ", &stop.maps_url)
        .push_bind(", arrive_time = ", Param::OptText(stop.arrive_time.clone()))
        .push_bind(", depart_time = ", Param::OptText(stop.depart_time.clone()))
        .push_bind(", open_hours = ", &stop.open_hours)
        .push_bind(
            ", reservation_time = ",
            Param::OptText(stop.reservation_time.clone()),
        )
        .push_bind(", transit_mode = ", stop.transit_mode.as_str())
        .push_bind(
            ", transit_minutes = ",
            Param::OptInt(stop.transit_minutes.map(i64::from)),
        )
        .push_bind(", distance_km = ", Param::OptFloat(stop.distance_km))
        .push_bind(", route_text = ", &stop.route_text)
        .push_bind(", transit_maps_url = ", &stop.transit_maps_url)
        .push_bind(
            ", route_polyline = ",
            Param::OptText(stop.route_polyline.clone()),
        )
        .push_bind(", lat = ", Param::OptFloat(stop.lat))
        .push_bind(", lng = ", Param::OptFloat(stop.lng))
        .push_bind(", formatted_address = ", &stop.formatted_address)
        .push_bind(
            ", google_place_id = ",
            Param::OptText(stop.google_place_id.clone()),
        )
        .push_bind(
            ", country_code = ",
            Param::OptText(stop.country_code.clone()),
        )
        .push_bind(", iana_tz = ", Param::OptText(stop.iana_tz.clone()))
        .push_bind(
            ", elevation_m = ",
            Param::OptInt(stop.elevation_m.map(i64::from)),
        )
        .push_bind(", parking = ", &stop.parking)
        .push_bind(", meal_note = ", &stop.meal_note)
        .push_bind(", tips_note = ", &stop.tips_note)
        .push_bind(", gas_note = ", &stop.gas_note)
        .push_bind(", weather_note = ", &stop.weather_note)
        .push_bind(", weather_url = ", &stop.weather_url)
        .push_bind(", file_ids_json = ", Param::jsonb(&stop.file_ids)?)
        .push_bind(", updated_at = ", Time(now))
        .push_bind(" WHERE id = ", Id(&stop.id))
        .push_bind(" AND container_id = ", Id(&stop.container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" RETURNING ")
        .push(STOP_COLUMNS);
    let stored: StopRow = scope
        .first(upd)
        .await?
        .ok_or_else(|| StoreError::not_found("stop"))?;
    Ok(stored.0)
}
