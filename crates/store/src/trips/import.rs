//! Atomic Trip bundle import (from `.xlsx`), Trash restore, and Container copy helpers.

use std::collections::BTreeMap;

use fvoci_model::{
    Container, ContainerKind, ContainerMember, ContainerRole, ContainerVisibility, TripBooking,
    TripContact, TripExpense, TripExpenseSplit, TripImportCounts, TripPackingItem, TripSettings,
    TripStop, TripTask, TripTraveler, TripWishlistItem, new_id,
};

use super::TripRawData;
use super::bookings::insert_booking_row;
use super::expenses::insert_expense_with_splits;
use super::guards::{Attach, put_record_files};
use super::prep::{insert_contact_row, insert_packing_row, insert_task_row};
use super::stops::insert_stop_row;
use super::wishlist::insert_wishlist_row;
use crate::Store;
use crate::containers;
use crate::db::{Id, OptId, Param, Scope, Time};
use crate::error::StoreError;

/// Parsed multi-tab Trip bundle ready for single-transaction import.
#[derive(Debug, Clone)]
pub struct TripImportBundle {
    /// Trip container title.
    pub title: String,
    /// Trip settings (currencies, dates, `allow_external_geo`, principles).
    pub settings: TripSettings,
    /// Travelers to insert (their IDs may be referenced by expenses/tasks/packing).
    pub travelers: Vec<TripTraveler>,
    /// Itinerary stops.
    pub stops: Vec<TripStop>,
    /// Plan B wishlist items.
    pub wishlist: Vec<TripWishlistItem>,
    /// Dedicated bookings.
    pub bookings: Vec<TripBooking>,
    /// Multi-currency expenses.
    pub expenses: Vec<TripExpense>,
    /// Pre-departure tasks.
    pub tasks: Vec<TripTask>,
    /// Packing checklist items.
    pub packing_items: Vec<TripPackingItem>,
    /// Emergency contacts.
    pub contacts: Vec<TripContact>,
}

/// Inserts `settings` verbatim for `container_id` inside an active transaction.
async fn write_settings(
    scope: &mut Scope<'_>,
    container_id: &str,
    settings: &TripSettings,
    now: i64,
) -> Result<(), StoreError> {
    let mut sql = scope.sql(
        "INSERT INTO trip_settings (org_id, container_id, start_date, end_date, \
         home_currency, default_trip_currency, exchange_rates_json, principles_json, \
         allow_external_geo, share_hide_expenses, share_hide_sensitive_notes, updated_at) \
         VALUES (",
    );
    sql.bind(scope.org()?)
        .push_bind(", ", Id(container_id))
        .push_bind(", ", Param::OptText(settings.start_date.clone()))
        .push_bind(", ", Param::OptText(settings.end_date.clone()))
        .push_bind(", ", &settings.home_currency)
        .push_bind(", ", &settings.default_trip_currency)
        .push_bind(", ", Param::jsonb(&settings.exchange_rates)?)
        .push_bind(", ", Param::jsonb(&settings.principles)?)
        .push_bind(", ", settings.allow_external_geo)
        .push_bind(", ", settings.share_hide_expenses)
        .push_bind(", ", settings.share_hide_sensitive_notes)
        .push_bind(
            ", ",
            Time(if settings.updated_at > 0 {
                settings.updated_at
            } else {
                now
            }),
        )
        .push(")");
    scope.execute(sql).await?;
    Ok(())
}

async fn write_traveler(
    scope: &mut Scope<'_>,
    container_id: &str,
    t: &TripTraveler,
    now: i64,
) -> Result<(), StoreError> {
    let mut sql = scope.sql(
        "INSERT INTO trip_travelers (org_id, id, container_id, sort_order, name, user_id, \
         role, active_from, active_until, created_at, updated_at) VALUES (",
    );
    sql.bind(scope.org()?)
        .push_bind(", ", Id(&t.id))
        .push_bind(", ", Id(container_id))
        .push_bind(", ", i64::from(t.sort_order))
        .push_bind(", ", &t.name)
        .push_bind(", ", OptId(t.user_id.as_deref().unwrap_or("")))
        .push_bind(", ", &t.role)
        .push_bind(", ", Param::OptText(t.active_from.clone()))
        .push_bind(", ", Param::OptText(t.active_until.clone()))
        .push_bind(
            ", ",
            Time(if t.created_at > 0 { t.created_at } else { now }),
        )
        .push_bind(
            ", ",
            Time(if t.updated_at > 0 { t.updated_at } else { now }),
        )
        .push(")");
    scope.execute(sql).await?;
    Ok(())
}

/// Restores all trip tables from `data` keeping original record IDs (for Trash restore),
/// with the files their stops, bookings and expenses attach.
pub(super) async fn write_raw_data(
    scope: &mut Scope<'_>,
    container_id: &str,
    data: &TripRawData,
) -> Result<(), StoreError> {
    let now = scope.now_millis();
    write_settings(scope, container_id, &data.settings, now).await?;
    for t in &data.travelers {
        write_traveler(scope, container_id, t, now).await?;
    }
    for s in &data.stops {
        let mut row = s.clone();
        row.container_id = container_id.to_owned();
        insert_stop_row(scope, &row).await?;
        attach_restored(scope, container_id, &row.id, &row.file_ids).await?;
    }
    for w in &data.wishlist {
        let mut row = w.clone();
        row.container_id = container_id.to_owned();
        insert_wishlist_row(scope, &row).await?;
    }
    for b in &data.bookings {
        let mut row = b.clone();
        row.container_id = container_id.to_owned();
        insert_booking_row(scope, &row).await?;
        attach_restored(scope, container_id, &row.id, &row.file_ids).await?;
    }
    for e in &data.expenses {
        let mut row = e.clone();
        row.container_id = container_id.to_owned();
        insert_expense_with_splits(scope, &row).await?;
        attach_restored(scope, container_id, &row.id, &row.file_ids).await?;
    }
    for task in &data.tasks {
        let mut row = task.clone();
        row.container_id = container_id.to_owned();
        insert_task_row(scope, &row).await?;
    }
    for p in &data.packing_items {
        let mut row = p.clone();
        row.container_id = container_id.to_owned();
        insert_packing_row(scope, &row).await?;
    }
    for c in &data.contacts {
        let mut row = c.clone();
        row.container_id = container_id.to_owned();
        insert_contact_row(scope, &row).await?;
    }
    Ok(())
}

/// Puts down the files a restored record attaches; a record with none has none to put.
async fn attach_restored(
    scope: &mut Scope<'_>,
    container_id: &str,
    record_id: &str,
    file_ids: &[String],
) -> Result<(), StoreError> {
    if file_ids.is_empty() {
        return Ok(());
    }
    put_record_files(scope, container_id, record_id, file_ids, Attach::Restored).await
}

/// Copies `raw` into a new container `target_id`, regenerating every primary key and
/// remapping all traveler references cleanly. The copy attaches no files: those of the
/// source are the source's, and a copy of a trip has no file records of its own.
pub(super) async fn clone_raw_data(
    scope: &mut Scope<'_>,
    target_id: &str,
    raw: &TripRawData,
) -> Result<(), StoreError> {
    let now = scope.now_millis();
    let cloned = rebuild_with_fresh_ids(target_id, raw, now);
    write_raw_data(scope, target_id, &cloned).await
}

fn rebuild_with_fresh_ids(target_id: &str, raw: &TripRawData, now: i64) -> TripRawData {
    let mut traveler_map: BTreeMap<&str, String> = BTreeMap::new();
    let travelers = raw
        .travelers
        .iter()
        .map(|t| {
            let mapped = new_id();
            traveler_map.insert(t.id.as_str(), mapped.clone());
            TripTraveler {
                id: mapped,
                container_id: target_id.to_owned(),
                user_id: None,
                created_at: now,
                updated_at: now,
                ..t.clone()
            }
        })
        .collect();
    let stops = raw
        .stops
        .iter()
        .map(|s| TripStop {
            id: new_id(),
            container_id: target_id.to_owned(),
            file_ids: Vec::new(),
            created_at: now,
            updated_at: now,
            ..s.clone()
        })
        .collect();
    let wishlist = raw
        .wishlist
        .iter()
        .map(|w| TripWishlistItem {
            id: new_id(),
            container_id: target_id.to_owned(),
            created_at: now,
            updated_at: now,
            ..w.clone()
        })
        .collect();
    let bookings = raw
        .bookings
        .iter()
        .map(|b| TripBooking {
            id: new_id(),
            container_id: target_id.to_owned(),
            file_ids: Vec::new(),
            created_at: now,
            updated_at: now,
            ..b.clone()
        })
        .collect();
    let (expenses, tasks, packing_items, contacts) =
        rebuild_tabs_3_and_4(target_id, raw, &traveler_map, now);
    TripRawData {
        settings: TripSettings {
            container_id: target_id.to_owned(),
            updated_at: now,
            ..raw.settings.clone()
        },
        travelers,
        stops,
        wishlist,
        bookings,
        expenses,
        tasks,
        packing_items,
        contacts,
    }
}

fn rebuild_tabs_3_and_4(
    target_id: &str,
    raw: &TripRawData,
    traveler_map: &BTreeMap<&str, String>,
    now: i64,
) -> (
    Vec<TripExpense>,
    Vec<TripTask>,
    Vec<TripPackingItem>,
    Vec<TripContact>,
) {
    let remap = |opt: &Option<String>| -> Option<String> {
        opt.as_deref()
            .and_then(|old| traveler_map.get(old))
            .cloned()
    };
    let expenses = raw
        .expenses
        .iter()
        .map(|e| TripExpense {
            id: new_id(),
            container_id: target_id.to_owned(),
            file_ids: Vec::new(),
            paid_by_traveler_id: remap(&e.paid_by_traveler_id),
            splits: e
                .splits
                .iter()
                .filter_map(|sp| {
                    traveler_map
                        .get(sp.traveler_id.as_str())
                        .map(|tid| TripExpenseSplit {
                            traveler_id: tid.clone(),
                            share_minor: sp.share_minor,
                            weight: sp.weight,
                        })
                })
                .collect(),
            created_at: now,
            updated_at: now,
            ..e.clone()
        })
        .collect();
    let tasks = raw
        .tasks
        .iter()
        .map(|task| TripTask {
            id: new_id(),
            container_id: target_id.to_owned(),
            assignee_traveler_id: remap(&task.assignee_traveler_id),
            created_at: now,
            updated_at: now,
            ..task.clone()
        })
        .collect();
    let packing_items = raw
        .packing_items
        .iter()
        .map(|p| TripPackingItem {
            id: new_id(),
            container_id: target_id.to_owned(),
            assignee_traveler_id: remap(&p.assignee_traveler_id),
            created_at: now,
            updated_at: now,
            ..p.clone()
        })
        .collect();
    let contacts = raw
        .contacts
        .iter()
        .map(|c| TripContact {
            id: new_id(),
            container_id: target_id.to_owned(),
            created_at: now,
            updated_at: now,
            ..c.clone()
        })
        .collect();
    (expenses, tasks, packing_items, contacts)
}

impl Store {
    /// Atomically creates a new `Trip` container and imports all parsed 4-tab records.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] or [`StoreError::InvalidContainer`] if creation fails.
    pub async fn import_trip_bundle(
        &self,
        workspace_id: &str,
        creator_id: &str,
        bundle: &TripImportBundle,
    ) -> Result<(Container, TripImportCounts), StoreError> {
        self.transaction(async |scope| {
            let now = scope.now_millis();
            let container_id = new_id();
            let container = Container {
                id: container_id.clone(),
                workspace_id: workspace_id.to_owned(),
                kind: ContainerKind::Trip,
                visibility: ContainerVisibility::Private,
                created_by: creator_id.to_owned(),
                modified_by: creator_id.to_owned(),
                title: bundle.title.clone(),
                created_at: now,
                updated_at: now,
                ..Container::default()
            };
            container.check_storable()?;
            containers::insert_container_row(scope, &container).await?;
            let admin = ContainerMember::new(&container_id, creator_id, ContainerRole::Admin);
            containers::save_member(scope, &admin).await?;

            let raw = TripRawData {
                settings: TripSettings {
                    container_id: container_id.clone(),
                    updated_at: now,
                    ..bundle.settings.clone()
                },
                travelers: bundle.travelers.clone(),
                stops: bundle.stops.clone(),
                wishlist: bundle.wishlist.clone(),
                bookings: bundle.bookings.clone(),
                expenses: bundle.expenses.clone(),
                tasks: bundle.tasks.clone(),
                packing_items: bundle.packing_items.clone(),
                contacts: bundle.contacts.clone(),
            };
            clone_raw_data(scope, &container_id, &raw).await?;
            let counts = TripImportCounts {
                travelers: bundle.travelers.len(),
                stops: bundle.stops.len(),
                wishlist: bundle.wishlist.len(),
                bookings: bundle.bookings.len(),
                expenses: bundle.expenses.len(),
                tasks: bundle.tasks.len(),
                packing_items: bundle.packing_items.len(),
                contacts: bundle.contacts.len(),
            };
            Ok((container, counts))
        })
        .await
    }
}
