//! The Plan B wishlist (`trip_wishlist`), and moving a stop into it and back.

use fvoci_model::{
    NewTripWishlistItem, TripList, TripStop, TripStopDemoteRequest, TripTransitMode,
    TripWishlistCategory, TripWishlistItem, TripWishlistItemPatch, TripWishlistPromoteRequest,
    compute_stay_minutes, new_id,
};

use super::guards::{Attach, ensure_room, put_record_files};
use super::stops::{
    STOP_COLUMNS, StopRow, check_coord_pair, enrich_coords, insert_stop_row, next_stop_sort_order,
};
use super::{lock_trip_container, require_trip_container, to_i32};
use crate::Store;
use crate::db::{FromRow, Id, Param, Row, Scope, Time};
use crate::error::StoreError;

const WISHLIST_COLUMNS: &str = "id, container_id, category, region, title, maps_url, lat, \
    lng, formatted_address, google_place_id, country_code, notes, sort_order, created_at, \
    updated_at";

struct WishlistRow(TripWishlistItem);

impl FromRow for WishlistRow {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        let cat_str = row.text(2)?;
        let category: TripWishlistCategory = cat_str.parse().map_err(|_| StoreError::Corrupt {
            column: "category",
            reason: format!("unknown wishlist category: {cat_str}"),
        })?;
        Ok(Self(TripWishlistItem {
            id: row.id(0)?,
            container_id: row.id(1)?,
            category,
            region: row.text(3)?,
            title: row.text(4)?,
            maps_url: row.text(5)?,
            lat: row.opt_float(6)?,
            lng: row.opt_float(7)?,
            formatted_address: row.opt_text(8)?,
            google_place_id: row.opt_text(9)?,
            country_code: row.opt_text(10)?,
            notes: row.text(11)?,
            sort_order: to_i32(row.int(12)?, "sort_order")?,
            created_at: row.time(13)?,
            updated_at: row.time(14)?,
        }))
    }
}

pub(super) async fn read_wishlist(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<Vec<TripWishlistItem>, StoreError> {
    let mut sql = scope.sql([
        "SELECT ",
        WISHLIST_COLUMNS,
        " FROM trip_wishlist WHERE container_id = ",
    ]);
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" ORDER BY sort_order ASC, id ASC");
    let rows: Vec<WishlistRow> = scope.all(sql).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

async fn next_wishlist_sort_order(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<i32, StoreError> {
    let mut sql = scope.sql(
        "SELECT CAST(COALESCE(MAX(sort_order), -10) AS BIGINT) FROM trip_wishlist \
         WHERE container_id = ",
    );
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?);
    let max_val: i64 = scope.first(sql).await?.unwrap_or(-10);
    to_i32(max_val.saturating_add(10), "sort_order")
}

pub(super) async fn insert_wishlist_row(
    scope: &mut Scope<'_>,
    item: &TripWishlistItem,
) -> Result<TripWishlistItem, StoreError> {
    let mut sql = scope.sql([
        "INSERT INTO trip_wishlist (org_id, ",
        WISHLIST_COLUMNS,
        ") VALUES (",
    ]);
    sql.bind(scope.org()?)
        .push_bind(", ", Id(&item.id))
        .push_bind(", ", Id(&item.container_id))
        .push_bind(", ", item.category.as_str())
        .push_bind(", ", &item.region)
        .push_bind(", ", &item.title)
        .push_bind(", ", &item.maps_url)
        .push_bind(", ", Param::OptFloat(item.lat))
        .push_bind(", ", Param::OptFloat(item.lng))
        .push_bind(", ", Param::OptText(item.formatted_address.clone()))
        .push_bind(", ", Param::OptText(item.google_place_id.clone()))
        .push_bind(", ", Param::OptText(item.country_code.clone()))
        .push_bind(", ", &item.notes)
        .push_bind(", ", i64::from(item.sort_order))
        .push_bind(", ", Time(item.created_at))
        .push_bind(", ", Time(item.updated_at))
        .push(") RETURNING ")
        .push(WISHLIST_COLUMNS);
    let stored: WishlistRow = scope
        .first(sql)
        .await?
        .ok_or_else(|| StoreError::not_found("wishlist item"))?;
    Ok(stored.0)
}

impl Store {
    /// Atomically moves an itinerary stop into the Plan B wishlist (`trip_wishlist`).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or stop is missing.
    pub async fn demote_trip_stop(
        &self,
        container_id: &str,
        stop_id: &str,
        request: &TripStopDemoteRequest,
    ) -> Result<TripWishlistItem, StoreError> {
        request.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            ensure_room(scope, container_id, TripList::Wishlist).await?;
            let mut sel = scope.sql(["SELECT ", STOP_COLUMNS, " FROM trip_stops WHERE id = "]);
            sel.bind(Id(stop_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            let Some(StopRow(stop)) = scope.first(sel).await? else {
                return Err(StoreError::not_found("stop"));
            };
            let mut del = scope.sql("DELETE FROM trip_stops WHERE id = ");
            del.bind(Id(stop_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            scope.execute(del).await?;
            // The wishlist keeps no files: the stop's attachments are attached no more.
            put_record_files(scope, container_id, stop_id, &[], Attach::Checked).await?;

            let sort_order = next_wishlist_sort_order(scope, container_id).await?;
            let now = scope.now_millis();
            let item = TripWishlistItem {
                id: new_id(),
                container_id: container_id.to_owned(),
                category: request.category,
                region: request.region.trim().to_owned(),
                title: stop.title,
                maps_url: stop.maps_url,
                lat: stop.lat,
                lng: stop.lng,
                formatted_address: (!stop.formatted_address.is_empty())
                    .then_some(stop.formatted_address),
                google_place_id: stop.google_place_id,
                country_code: stop.country_code,
                notes: stop.tips_note,
                sort_order,
                created_at: now,
                updated_at: now,
            };
            insert_wishlist_row(scope, &item).await
        })
        .await
    }

    /// Lists all Plan B wishlist items of a `Trip` ordered by `(sort_order, id)`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`.
    pub async fn list_trip_wishlist(
        &self,
        container_id: &str,
    ) -> Result<Vec<TripWishlistItem>, StoreError> {
        self.with_conn(async |scope| {
            require_trip_container(scope, container_id).await?;
            read_wishlist(scope, container_id).await
        })
        .await
    }

    /// Creates a new Plan B wishlist item on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn create_trip_wishlist_item(
        &self,
        container_id: &str,
        input: &NewTripWishlistItem,
    ) -> Result<TripWishlistItem, StoreError> {
        input.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            ensure_room(scope, container_id, TripList::Wishlist).await?;
            let sort_order = match input.sort_order {
                Some(order) => order,
                None => next_wishlist_sort_order(scope, container_id).await?,
            };
            let (lat, lng) = enrich_coords(input.lat, input.lng, &input.maps_url);
            let now = scope.now_millis();
            let item = TripWishlistItem {
                id: new_id(),
                container_id: container_id.to_owned(),
                category: input.category,
                region: input.region.trim().to_owned(),
                title: input.title.trim().to_owned(),
                maps_url: input.maps_url.clone(),
                lat,
                lng,
                formatted_address: input.formatted_address.clone(),
                google_place_id: input.google_place_id.clone(),
                country_code: input.country_code.clone(),
                notes: input.notes.clone(),
                sort_order,
                created_at: now,
                updated_at: now,
            };
            insert_wishlist_row(scope, &item).await
        })
        .await
    }

    /// Patches an existing Plan B wishlist item on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or item is missing, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn patch_trip_wishlist_item(
        &self,
        container_id: &str,
        item_id: &str,
        patch: &TripWishlistItemPatch,
    ) -> Result<TripWishlistItem, StoreError> {
        patch.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sel = scope.sql([
                "SELECT ",
                WISHLIST_COLUMNS,
                " FROM trip_wishlist WHERE id = ",
            ]);
            sel.bind(Id(item_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            let Some(WishlistRow(mut current)) = scope.first(sel).await? else {
                return Err(StoreError::not_found("wishlist item"));
            };
            if let Some(v) = patch.category {
                current.category = v;
            }
            if let Some(v) = &patch.region {
                current.region = v.trim().to_owned();
            }
            if let Some(v) = &patch.title {
                current.title = v.trim().to_owned();
            }
            if let Some(v) = &patch.maps_url {
                current.maps_url.clone_from(v);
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
            if let Some(v) = &patch.notes {
                current.notes.clone_from(v);
            }
            if let Some(v) = patch.sort_order {
                current.sort_order = v;
            }
            check_coord_pair(current.lat, current.lng)?;
            let now = scope.now_millis();
            let mut upd = scope.sql("UPDATE trip_wishlist SET category = ");
            upd.bind(current.category.as_str())
                .push_bind(", region = ", &current.region)
                .push_bind(", title = ", &current.title)
                .push_bind(", maps_url = ", &current.maps_url)
                .push_bind(", lat = ", Param::OptFloat(current.lat))
                .push_bind(", lng = ", Param::OptFloat(current.lng))
                .push_bind(
                    ", formatted_address = ",
                    Param::OptText(current.formatted_address.clone()),
                )
                .push_bind(
                    ", google_place_id = ",
                    Param::OptText(current.google_place_id.clone()),
                )
                .push_bind(
                    ", country_code = ",
                    Param::OptText(current.country_code.clone()),
                )
                .push_bind(", notes = ", &current.notes)
                .push_bind(", sort_order = ", i64::from(current.sort_order))
                .push_bind(", updated_at = ", Time(now))
                .push_bind(" WHERE id = ", Id(item_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?)
                .push(" RETURNING ")
                .push(WISHLIST_COLUMNS);
            let stored: WishlistRow = scope
                .first(upd)
                .await?
                .ok_or_else(|| StoreError::not_found("wishlist item"))?;
            Ok(stored.0)
        })
        .await
    }

    /// Deletes a Plan B wishlist item from a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or item is missing.
    pub async fn delete_trip_wishlist_item(
        &self,
        container_id: &str,
        item_id: &str,
    ) -> Result<(), StoreError> {
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sql = scope.sql("DELETE FROM trip_wishlist WHERE id = ");
            sql.bind(Id(item_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found("wishlist item"));
            }
            Ok(())
        })
        .await
    }

    /// Atomically promotes a Plan B wishlist item into an itinerary stop on `request.day_date`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or wishlist item is missing, or
    /// [`StoreError::Refused`] if `dayDate` or times are invalid.
    pub async fn promote_trip_wishlist_item(
        &self,
        container_id: &str,
        item_id: &str,
        request: &TripWishlistPromoteRequest,
    ) -> Result<TripStop, StoreError> {
        request.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            ensure_room(scope, container_id, TripList::Stops).await?;
            let mut sel = scope.sql([
                "SELECT ",
                WISHLIST_COLUMNS,
                " FROM trip_wishlist WHERE id = ",
            ]);
            sel.bind(Id(item_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            let Some(WishlistRow(item)) = scope.first(sel).await? else {
                return Err(StoreError::not_found("wishlist item"));
            };
            let mut del = scope.sql("DELETE FROM trip_wishlist WHERE id = ");
            del.bind(Id(item_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            scope.execute(del).await?;

            let sort_order = match request.sort_order {
                Some(order) => order,
                None => next_stop_sort_order(scope, container_id, &request.day_date).await?,
            };
            let now = scope.now_millis();
            let stop = TripStop {
                id: new_id(),
                container_id: container_id.to_owned(),
                day_date: request.day_date.clone(),
                sort_order,
                title: item.title,
                place_name: String::new(),
                maps_url: item.maps_url,
                arrive_time: request.arrive_time.clone(),
                depart_time: request.depart_time.clone(),
                stay_minutes: compute_stay_minutes(
                    request.arrive_time.as_deref(),
                    request.depart_time.as_deref(),
                ),
                open_hours: String::new(),
                reservation_time: None,
                transit_mode: TripTransitMode::None,
                transit_minutes: None,
                distance_km: None,
                route_text: String::new(),
                transit_maps_url: String::new(),
                route_polyline: None,
                lat: item.lat,
                lng: item.lng,
                formatted_address: item.formatted_address.unwrap_or_default(),
                google_place_id: item.google_place_id,
                country_code: item.country_code,
                iana_tz: None,
                elevation_m: None,
                parking: String::new(),
                meal_note: String::new(),
                tips_note: item.notes,
                gas_note: String::new(),
                weather_note: String::new(),
                weather_url: String::new(),
                file_ids: Vec::new(),
                transit_conflict_minutes: None,
                hours_or_reservation_warning: None,
                created_at: now,
                updated_at: now,
            };
            insert_stop_row(scope, &stop).await
        })
        .await
    }
}
