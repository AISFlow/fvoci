//! Pre-departure tasks (`trip_tasks`), packing checklist (`trip_packing_items`),
//! and emergency contacts (`trip_contacts`), Tab 4.

use fvoci_model::{
    NewTripContact, NewTripPackingItem, NewTripTask, TripContact, TripContactPatch, TripList,
    TripPackingItem, TripPackingItemPatch, TripPackingScope, TripTask, TripTaskPatch, new_id,
};

use super::guards::ensure_room;
use super::{
    ensure_traveler_in_trip, lock_trip_container, opt_id_col, require_trip_container, to_i32,
};
use crate::Store;
use crate::db::{FromRow, Id, OptId, Param, Row, Scope, Time};
use crate::error::StoreError;

const TASK_COLUMNS: &str = "id, container_id, title, category, due_date, assignee_traveler_id, \
    done, notes, sort_order, created_at, updated_at";

const PACKING_COLUMNS: &str = "id, container_id, title, category, scope, assignee_traveler_id, \
    quantity, packed, notes, sort_order, created_at, updated_at";

const CONTACT_COLUMNS: &str = "id, container_id, name, role_or_label, phone, email, address, \
    notes, needs_input, sort_order, created_at, updated_at";

struct TaskRow(TripTask);

impl FromRow for TaskRow {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        Ok(Self(TripTask {
            id: row.id(0)?,
            container_id: row.id(1)?,
            title: row.text(2)?,
            category: row.text(3)?,
            due_date: row.opt_text(4)?,
            assignee_traveler_id: opt_id_col(row, 5)?,
            done: row.bool(6)?,
            notes: row.text(7)?,
            sort_order: to_i32(row.int(8)?, "sort_order")?,
            created_at: row.time(9)?,
            updated_at: row.time(10)?,
        }))
    }
}

struct PackingRow(TripPackingItem);

impl FromRow for PackingRow {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        let scope_str = row.text(4)?;
        let scope: TripPackingScope = scope_str.parse().map_err(|_| StoreError::Corrupt {
            column: "scope",
            reason: format!("unknown packing scope: {scope_str}"),
        })?;
        Ok(Self(TripPackingItem {
            id: row.id(0)?,
            container_id: row.id(1)?,
            title: row.text(2)?,
            category: row.text(3)?,
            scope,
            assignee_traveler_id: opt_id_col(row, 5)?,
            quantity: to_i32(row.int(6)?, "quantity")?,
            packed: row.bool(7)?,
            notes: row.text(8)?,
            sort_order: to_i32(row.int(9)?, "sort_order")?,
            created_at: row.time(10)?,
            updated_at: row.time(11)?,
        }))
    }
}

struct ContactRow(TripContact);

impl FromRow for ContactRow {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        Ok(Self(TripContact {
            id: row.id(0)?,
            container_id: row.id(1)?,
            name: row.text(2)?,
            role_or_label: row.text(3)?,
            phone: row.text(4)?,
            email: row.text(5)?,
            address: row.text(6)?,
            notes: row.text(7)?,
            needs_input: row.bool(8)?,
            sort_order: to_i32(row.int(9)?, "sort_order")?,
            created_at: row.time(10)?,
            updated_at: row.time(11)?,
        }))
    }
}

pub(super) async fn read_tasks(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<Vec<TripTask>, StoreError> {
    let mut sql = scope.sql([
        "SELECT ",
        TASK_COLUMNS,
        " FROM trip_tasks WHERE container_id = ",
    ]);
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" ORDER BY done ASC, sort_order ASC, id ASC");
    Ok(scope
        .all::<Vec<_>, TaskRow>(sql)
        .await?
        .into_iter()
        .map(|r| r.0)
        .collect())
}

pub(super) async fn read_packing(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<Vec<TripPackingItem>, StoreError> {
    let mut sql = scope.sql([
        "SELECT ",
        PACKING_COLUMNS,
        " FROM trip_packing_items WHERE container_id = ",
    ]);
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" ORDER BY scope ASC, sort_order ASC, id ASC");
    Ok(scope
        .all::<Vec<_>, PackingRow>(sql)
        .await?
        .into_iter()
        .map(|r| r.0)
        .collect())
}

pub(super) async fn read_contacts(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<Vec<TripContact>, StoreError> {
    let mut sql = scope.sql([
        "SELECT ",
        CONTACT_COLUMNS,
        " FROM trip_contacts WHERE container_id = ",
    ]);
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" ORDER BY needs_input DESC, sort_order ASC, id ASC");
    Ok(scope
        .all::<Vec<_>, ContactRow>(sql)
        .await?
        .into_iter()
        .map(|r| r.0)
        .collect())
}

pub(super) async fn insert_task_row(
    scope: &mut Scope<'_>,
    t: &TripTask,
) -> Result<TripTask, StoreError> {
    let mut sql = scope.sql([
        "INSERT INTO trip_tasks (org_id, ",
        TASK_COLUMNS,
        ") VALUES (",
    ]);
    sql.bind(scope.org()?)
        .push_bind(", ", Id(&t.id))
        .push_bind(", ", Id(&t.container_id))
        .push_bind(", ", &t.title)
        .push_bind(", ", &t.category)
        .push_bind(", ", Param::OptText(t.due_date.clone()))
        .push_bind(", ", OptId(t.assignee_traveler_id.as_deref().unwrap_or("")))
        .push_bind(", ", t.done)
        .push_bind(", ", &t.notes)
        .push_bind(", ", i64::from(t.sort_order))
        .push_bind(", ", Time(t.created_at))
        .push_bind(", ", Time(t.updated_at))
        .push(") RETURNING ")
        .push(TASK_COLUMNS);
    Ok(scope
        .first::<TaskRow>(sql)
        .await?
        .ok_or_else(|| StoreError::not_found("task"))?
        .0)
}

pub(super) async fn insert_packing_row(
    scope: &mut Scope<'_>,
    p: &TripPackingItem,
) -> Result<TripPackingItem, StoreError> {
    let mut sql = scope.sql([
        "INSERT INTO trip_packing_items (org_id, ",
        PACKING_COLUMNS,
        ") VALUES (",
    ]);
    sql.bind(scope.org()?)
        .push_bind(", ", Id(&p.id))
        .push_bind(", ", Id(&p.container_id))
        .push_bind(", ", &p.title)
        .push_bind(", ", &p.category)
        .push_bind(", ", p.scope.as_str())
        .push_bind(", ", OptId(p.assignee_traveler_id.as_deref().unwrap_or("")))
        .push_bind(", ", i64::from(p.quantity))
        .push_bind(", ", p.packed)
        .push_bind(", ", &p.notes)
        .push_bind(", ", i64::from(p.sort_order))
        .push_bind(", ", Time(p.created_at))
        .push_bind(", ", Time(p.updated_at))
        .push(") RETURNING ")
        .push(PACKING_COLUMNS);
    Ok(scope
        .first::<PackingRow>(sql)
        .await?
        .ok_or_else(|| StoreError::not_found("packing item"))?
        .0)
}

pub(super) async fn insert_contact_row(
    scope: &mut Scope<'_>,
    c: &TripContact,
) -> Result<TripContact, StoreError> {
    let mut sql = scope.sql([
        "INSERT INTO trip_contacts (org_id, ",
        CONTACT_COLUMNS,
        ") VALUES (",
    ]);
    sql.bind(scope.org()?)
        .push_bind(", ", Id(&c.id))
        .push_bind(", ", Id(&c.container_id))
        .push_bind(", ", &c.name)
        .push_bind(", ", &c.role_or_label)
        .push_bind(", ", &c.phone)
        .push_bind(", ", &c.email)
        .push_bind(", ", &c.address)
        .push_bind(", ", &c.notes)
        .push_bind(", ", c.needs_input)
        .push_bind(", ", i64::from(c.sort_order))
        .push_bind(", ", Time(c.created_at))
        .push_bind(", ", Time(c.updated_at))
        .push(") RETURNING ")
        .push(CONTACT_COLUMNS);
    Ok(scope
        .first::<ContactRow>(sql)
        .await?
        .ok_or_else(|| StoreError::not_found("contact"))?
        .0)
}

async fn next_order(
    scope: &mut Scope<'_>,
    table: &'static str,
    container_id: &str,
) -> Result<i32, StoreError> {
    let mut sql = scope.sql([
        "SELECT CAST(COALESCE(MAX(sort_order), -10) AS BIGINT) FROM ",
        table,
        " WHERE container_id = ",
    ]);
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?);
    let max_val: i64 = scope.first(sql).await?.unwrap_or(-10);
    to_i32(max_val.saturating_add(10), "sort_order")
}

impl Store {
    /// Lists pre-departure tasks of a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`.
    pub async fn list_trip_tasks(&self, container_id: &str) -> Result<Vec<TripTask>, StoreError> {
        self.with_conn(async |scope| {
            require_trip_container(scope, container_id).await?;
            read_tasks(scope, container_id).await
        })
        .await
    }

    /// Creates a new pre-departure task on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn create_trip_task(
        &self,
        container_id: &str,
        input: &NewTripTask,
    ) -> Result<TripTask, StoreError> {
        input.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            ensure_room(scope, container_id, TripList::Tasks).await?;
            ensure_traveler_in_trip(
                scope,
                container_id,
                input.assignee_traveler_id.as_deref(),
                "assigneeTravelerId",
            )
            .await?;
            let sort_order = match input.sort_order {
                Some(v) => v,
                None => next_order(scope, "trip_tasks", container_id).await?,
            };
            let now = scope.now_millis();
            let task = TripTask {
                id: new_id(),
                container_id: container_id.to_owned(),
                title: input.title.trim().to_owned(),
                category: input.category.trim().to_owned(),
                due_date: input.due_date.clone(),
                assignee_traveler_id: input.assignee_traveler_id.clone(),
                done: input.done,
                notes: input.notes.clone(),
                sort_order,
                created_at: now,
                updated_at: now,
            };
            insert_task_row(scope, &task).await
        })
        .await
    }

    /// Patches an existing pre-departure task on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or task is missing, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn patch_trip_task(
        &self,
        container_id: &str,
        task_id: &str,
        patch: &TripTaskPatch,
    ) -> Result<TripTask, StoreError> {
        patch.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sel = scope.sql(["SELECT ", TASK_COLUMNS, " FROM trip_tasks WHERE id = "]);
            sel.bind(Id(task_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            let Some(TaskRow(mut cur)) = scope.first(sel).await? else {
                return Err(StoreError::not_found("task"));
            };
            if let Some(v) = &patch.title {
                cur.title = v.trim().to_owned();
            }
            if let Some(v) = &patch.category {
                cur.category = v.trim().to_owned();
            }
            if let Some(v) = &patch.due_date {
                cur.due_date.clone_from(v);
            }
            if let Some(v) = &patch.assignee_traveler_id {
                cur.assignee_traveler_id.clone_from(v);
            }
            if let Some(v) = patch.done {
                cur.done = v;
            }
            if let Some(v) = &patch.notes {
                cur.notes.clone_from(v);
            }
            if let Some(v) = patch.sort_order {
                cur.sort_order = v;
            }
            ensure_traveler_in_trip(
                scope,
                container_id,
                cur.assignee_traveler_id.as_deref(),
                "assigneeTravelerId",
            )
            .await?;
            let now = scope.now_millis();
            let mut upd = scope.sql("UPDATE trip_tasks SET title = ");
            upd.bind(&cur.title)
                .push_bind(", category = ", &cur.category)
                .push_bind(", due_date = ", Param::OptText(cur.due_date.clone()))
                .push_bind(
                    ", assignee_traveler_id = ",
                    OptId(cur.assignee_traveler_id.as_deref().unwrap_or("")),
                )
                .push_bind(", done = ", cur.done)
                .push_bind(", notes = ", &cur.notes)
                .push_bind(", sort_order = ", i64::from(cur.sort_order))
                .push_bind(", updated_at = ", Time(now))
                .push_bind(" WHERE id = ", Id(task_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?)
                .push(" RETURNING ")
                .push(TASK_COLUMNS);
            Ok(scope
                .first::<TaskRow>(upd)
                .await?
                .ok_or_else(|| StoreError::not_found("task"))?
                .0)
        })
        .await
    }

    /// Deletes a pre-departure task from a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or task is missing.
    pub async fn delete_trip_task(
        &self,
        container_id: &str,
        task_id: &str,
    ) -> Result<(), StoreError> {
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sql = scope.sql("DELETE FROM trip_tasks WHERE id = ");
            sql.bind(Id(task_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found("task"));
            }
            Ok(())
        })
        .await
    }

    /// Lists packing checklist items of a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`.
    pub async fn list_trip_packing_items(
        &self,
        container_id: &str,
    ) -> Result<Vec<TripPackingItem>, StoreError> {
        self.with_conn(async |scope| {
            require_trip_container(scope, container_id).await?;
            read_packing(scope, container_id).await
        })
        .await
    }

    /// Creates a new packing checklist item on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn create_trip_packing_item(
        &self,
        container_id: &str,
        input: &NewTripPackingItem,
    ) -> Result<TripPackingItem, StoreError> {
        input.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            ensure_room(scope, container_id, TripList::Packing).await?;
            ensure_traveler_in_trip(
                scope,
                container_id,
                input.assignee_traveler_id.as_deref(),
                "assigneeTravelerId",
            )
            .await?;
            let sort_order = match input.sort_order {
                Some(v) => v,
                None => next_order(scope, "trip_packing_items", container_id).await?,
            };
            let now = scope.now_millis();
            let item = TripPackingItem {
                id: new_id(),
                container_id: container_id.to_owned(),
                title: input.title.trim().to_owned(),
                category: input.category.trim().to_owned(),
                scope: input.scope,
                assignee_traveler_id: input.assignee_traveler_id.clone(),
                quantity: input.quantity,
                packed: input.packed,
                notes: input.notes.clone(),
                sort_order,
                created_at: now,
                updated_at: now,
            };
            insert_packing_row(scope, &item).await
        })
        .await
    }

    /// Patches an existing packing checklist item on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or item is missing, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn patch_trip_packing_item(
        &self,
        container_id: &str,
        item_id: &str,
        patch: &TripPackingItemPatch,
    ) -> Result<TripPackingItem, StoreError> {
        patch.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sel = scope.sql([
                "SELECT ",
                PACKING_COLUMNS,
                " FROM trip_packing_items WHERE id = ",
            ]);
            sel.bind(Id(item_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            let Some(PackingRow(mut cur)) = scope.first(sel).await? else {
                return Err(StoreError::not_found("packing item"));
            };
            apply_packing_patch(&mut cur, patch);
            ensure_traveler_in_trip(
                scope,
                container_id,
                cur.assignee_traveler_id.as_deref(),
                "assigneeTravelerId",
            )
            .await?;
            let now = scope.now_millis();
            let mut upd = scope.sql("UPDATE trip_packing_items SET title = ");
            upd.bind(&cur.title)
                .push_bind(", category = ", &cur.category)
                .push_bind(", scope = ", cur.scope.as_str())
                .push_bind(
                    ", assignee_traveler_id = ",
                    OptId(cur.assignee_traveler_id.as_deref().unwrap_or("")),
                )
                .push_bind(", quantity = ", i64::from(cur.quantity))
                .push_bind(", packed = ", cur.packed)
                .push_bind(", notes = ", &cur.notes)
                .push_bind(", sort_order = ", i64::from(cur.sort_order))
                .push_bind(", updated_at = ", Time(now))
                .push_bind(" WHERE id = ", Id(item_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?)
                .push(" RETURNING ")
                .push(PACKING_COLUMNS);
            Ok(scope
                .first::<PackingRow>(upd)
                .await?
                .ok_or_else(|| StoreError::not_found("packing item"))?
                .0)
        })
        .await
    }

    /// Deletes a packing checklist item from a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or item is missing.
    pub async fn delete_trip_packing_item(
        &self,
        container_id: &str,
        item_id: &str,
    ) -> Result<(), StoreError> {
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sql = scope.sql("DELETE FROM trip_packing_items WHERE id = ");
            sql.bind(Id(item_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found("packing item"));
            }
            Ok(())
        })
        .await
    }

    /// Lists emergency contacts of a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`.
    pub async fn list_trip_contacts(
        &self,
        container_id: &str,
    ) -> Result<Vec<TripContact>, StoreError> {
        self.with_conn(async |scope| {
            require_trip_container(scope, container_id).await?;
            read_contacts(scope, container_id).await
        })
        .await
    }

    /// Creates a new emergency contact on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn create_trip_contact(
        &self,
        container_id: &str,
        input: &NewTripContact,
    ) -> Result<TripContact, StoreError> {
        input.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            ensure_room(scope, container_id, TripList::Contacts).await?;
            let sort_order = match input.sort_order {
                Some(v) => v,
                None => next_order(scope, "trip_contacts", container_id).await?,
            };
            let now = scope.now_millis();
            let contact = TripContact {
                id: new_id(),
                container_id: container_id.to_owned(),
                name: input.name.trim().to_owned(),
                role_or_label: input.role_or_label.trim().to_owned(),
                phone: input.phone.clone(),
                email: input.email.clone(),
                address: input.address.clone(),
                notes: input.notes.clone(),
                needs_input: input.needs_input,
                sort_order,
                created_at: now,
                updated_at: now,
            };
            insert_contact_row(scope, &contact).await
        })
        .await
    }

    /// Patches an existing emergency contact on a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or contact is missing, or
    /// [`StoreError::Refused`] on validation failure.
    pub async fn patch_trip_contact(
        &self,
        container_id: &str,
        contact_id: &str,
        patch: &TripContactPatch,
    ) -> Result<TripContact, StoreError> {
        patch.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sel = scope.sql([
                "SELECT ",
                CONTACT_COLUMNS,
                " FROM trip_contacts WHERE id = ",
            ]);
            sel.bind(Id(contact_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            let Some(ContactRow(mut cur)) = scope.first(sel).await? else {
                return Err(StoreError::not_found("contact"));
            };
            apply_contact_patch(&mut cur, patch);
            let now = scope.now_millis();
            let mut upd = scope.sql("UPDATE trip_contacts SET name = ");
            upd.bind(&cur.name)
                .push_bind(", role_or_label = ", &cur.role_or_label)
                .push_bind(", phone = ", &cur.phone)
                .push_bind(", email = ", &cur.email)
                .push_bind(", address = ", &cur.address)
                .push_bind(", notes = ", &cur.notes)
                .push_bind(", needs_input = ", cur.needs_input)
                .push_bind(", sort_order = ", i64::from(cur.sort_order))
                .push_bind(", updated_at = ", Time(now))
                .push_bind(" WHERE id = ", Id(contact_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?)
                .push(" RETURNING ")
                .push(CONTACT_COLUMNS);
            Ok(scope
                .first::<ContactRow>(upd)
                .await?
                .ok_or_else(|| StoreError::not_found("contact"))?
                .0)
        })
        .await
    }

    /// Deletes an emergency contact from a `Trip`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or contact is missing.
    pub async fn delete_trip_contact(
        &self,
        container_id: &str,
        contact_id: &str,
    ) -> Result<(), StoreError> {
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sql = scope.sql("DELETE FROM trip_contacts WHERE id = ");
            sql.bind(Id(contact_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found("contact"));
            }
            Ok(())
        })
        .await
    }
}

fn apply_packing_patch(cur: &mut TripPackingItem, patch: &TripPackingItemPatch) {
    if let Some(v) = &patch.title {
        v.trim().clone_into(&mut cur.title);
    }
    if let Some(v) = &patch.category {
        v.trim().clone_into(&mut cur.category);
    }
    if let Some(v) = patch.scope {
        cur.scope = v;
    }
    if let Some(v) = &patch.assignee_traveler_id {
        cur.assignee_traveler_id.clone_from(v);
    }
    if let Some(v) = patch.quantity {
        cur.quantity = v;
    }
    if let Some(v) = patch.packed {
        cur.packed = v;
    }
    if let Some(v) = &patch.notes {
        cur.notes.clone_from(v);
    }
    if let Some(v) = patch.sort_order {
        cur.sort_order = v;
    }
}

fn apply_contact_patch(cur: &mut TripContact, patch: &TripContactPatch) {
    if let Some(v) = &patch.name {
        v.trim().clone_into(&mut cur.name);
    }
    if let Some(v) = &patch.role_or_label {
        v.trim().clone_into(&mut cur.role_or_label);
    }
    if let Some(v) = &patch.phone {
        cur.phone.clone_from(v);
    }
    if let Some(v) = &patch.email {
        cur.email.clone_from(v);
    }
    if let Some(v) = &patch.address {
        cur.address.clone_from(v);
    }
    if let Some(v) = &patch.notes {
        cur.notes.clone_from(v);
    }
    if let Some(v) = patch.needs_input {
        cur.needs_input = v;
    }
    if let Some(v) = patch.sort_order {
        cur.sort_order = v;
    }
}
