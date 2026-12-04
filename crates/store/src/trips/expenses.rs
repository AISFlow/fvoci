//! Multi-currency expenses (`trip_expenses`) and per-traveler splits (`trip_expense_splits`),
//! Tab 3.

use std::collections::BTreeMap;

use fvoci_model::{
    NewTripExpense, Refusals, TripExpense, TripExpenseCategory, TripExpensePatch, TripExpenseSplit,
    TripExpenseSplitInput, TripExpenseSplitMode, TripList, new_id, validate_expense_splits,
};

use super::guards::{Attach, ensure_room, put_record_files};
use super::{
    ensure_traveler_in_trip, lock_trip_container, opt_id_col, parse_string_vec,
    require_trip_container, to_i32,
};
use crate::Store;
use crate::db::{FromRow, Id, OptId, Param, Row, Scope, Time};
use crate::error::StoreError;

const EXPENSE_COLUMNS: &str = "id, container_id, expense_date, category, title, \
    paid_by_traveler_id, amount_minor, currency, split_mode, notes, file_ids_json, \
    created_at, updated_at";

struct ExpenseRow(TripExpense);

impl FromRow for ExpenseRow {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        let cat_str = row.text(3)?;
        let category: TripExpenseCategory = cat_str.parse().map_err(|_| StoreError::Corrupt {
            column: "category",
            reason: format!("unknown expense category: {cat_str}"),
        })?;
        let mode_str = row.text(8)?;
        let split_mode: TripExpenseSplitMode =
            mode_str.parse().map_err(|_| StoreError::Corrupt {
                column: "split_mode",
                reason: format!("unknown split_mode: {mode_str}"),
            })?;
        Ok(Self(TripExpense {
            id: row.id(0)?,
            container_id: row.id(1)?,
            expense_date: row.text(2)?,
            category,
            title: row.text(4)?,
            paid_by_traveler_id: opt_id_col(row, 5)?,
            amount_minor: row.int(6)?,
            currency: row.text(7)?,
            split_mode,
            splits: Vec::new(),
            notes: row.text(9)?,
            file_ids: parse_string_vec(row, 10, "file_ids_json")?,
            created_at: row.time(11)?,
            updated_at: row.time(12)?,
        }))
    }
}

struct SplitRow {
    expense_id: String,
    split: TripExpenseSplit,
}

impl FromRow for SplitRow {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        Ok(Self {
            expense_id: row.id(0)?,
            split: TripExpenseSplit {
                traveler_id: row.id(1)?,
                share_minor: row.int(2)?,
                weight: to_i32(row.int(3)?, "weight")?,
            },
        })
    }
}

pub(super) async fn read_expenses(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<Vec<TripExpense>, StoreError> {
    let mut sql = scope.sql([
        "SELECT ",
        EXPENSE_COLUMNS,
        " FROM trip_expenses WHERE container_id = ",
    ]);
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" ORDER BY expense_date ASC, created_at ASC, id ASC");
    let mut expenses: Vec<TripExpense> = scope
        .all::<Vec<_>, ExpenseRow>(sql)
        .await?
        .into_iter()
        .map(|r| r.0)
        .collect();
    if expenses.is_empty() {
        return Ok(expenses);
    }

    let mut split_sql = scope.sql(
        "SELECT expense_id, traveler_id, share_minor, weight FROM trip_expense_splits \
         WHERE container_id = ",
    );
    split_sql
        .bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" ORDER BY expense_id ASC, traveler_id ASC");
    let mut by_expense: BTreeMap<String, Vec<TripExpenseSplit>> = BTreeMap::new();
    for row in scope.all::<Vec<_>, SplitRow>(split_sql).await? {
        by_expense
            .entry(row.expense_id)
            .or_default()
            .push(row.split);
    }
    for expense in &mut expenses {
        if let Some(splits) = by_expense.remove(&expense.id) {
            expense.splits = splits;
        }
    }
    Ok(expenses)
}

pub(super) async fn insert_expense_with_splits(
    scope: &mut Scope<'_>,
    expense: &TripExpense,
) -> Result<TripExpense, StoreError> {
    let mut sql = scope.sql([
        "INSERT INTO trip_expenses (org_id, ",
        EXPENSE_COLUMNS,
        ") VALUES (",
    ]);
    sql.bind(scope.org()?)
        .push_bind(", ", Id(&expense.id))
        .push_bind(", ", Id(&expense.container_id))
        .push_bind(", ", &expense.expense_date)
        .push_bind(", ", expense.category.as_str())
        .push_bind(", ", &expense.title)
        .push_bind(
            ", ",
            OptId(expense.paid_by_traveler_id.as_deref().unwrap_or("")),
        )
        .push_bind(", ", expense.amount_minor)
        .push_bind(", ", &expense.currency)
        .push_bind(", ", expense.split_mode.as_str())
        .push_bind(", ", &expense.notes)
        .push_bind(", ", Param::jsonb(&expense.file_ids)?)
        .push_bind(", ", Time(expense.created_at))
        .push_bind(", ", Time(expense.updated_at))
        .push(") RETURNING ")
        .push(EXPENSE_COLUMNS);
    let mut stored = scope
        .first::<ExpenseRow>(sql)
        .await?
        .ok_or_else(|| StoreError::not_found("expense"))?
        .0;
    stored.splits =
        replace_splits(scope, &expense.container_id, &expense.id, &expense.splits).await?;
    Ok(stored)
}

async fn replace_splits(
    scope: &mut Scope<'_>,
    container_id: &str,
    expense_id: &str,
    splits: &[TripExpenseSplit],
) -> Result<Vec<TripExpenseSplit>, StoreError> {
    let mut del = scope.sql("DELETE FROM trip_expense_splits WHERE expense_id = ");
    del.bind(Id(expense_id))
        .push_bind(" AND container_id = ", Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?);
    scope.execute(del).await?;
    for split in splits {
        let mut ins = scope.sql(
            "INSERT INTO trip_expense_splits \
             (org_id, container_id, expense_id, traveler_id, share_minor, weight) VALUES (",
        );
        ins.bind(scope.org()?)
            .push_bind(", ", Id(container_id))
            .push_bind(", ", Id(expense_id))
            .push_bind(", ", Id(&split.traveler_id))
            .push_bind(", ", split.share_minor)
            .push_bind(", ", i64::from(split.weight))
            .push(")");
        scope.execute(ins).await?;
    }
    let mut out = splits.to_vec();
    out.sort_by(|a, b| a.traveler_id.cmp(&b.traveler_id));
    Ok(out)
}

async fn verify_expense_travelers(
    scope: &mut Scope<'_>,
    container_id: &str,
    payer: Option<&str>,
    splits: &[TripExpenseSplit],
) -> Result<(), StoreError> {
    ensure_traveler_in_trip(scope, container_id, payer, "paidByTravelerId").await?;
    for split in splits {
        ensure_traveler_in_trip(scope, container_id, Some(&split.traveler_id), "splits").await?;
    }
    Ok(())
}

fn splits_from_input(inputs: &[TripExpenseSplitInput]) -> Vec<TripExpenseSplit> {
    inputs
        .iter()
        .map(|s| TripExpenseSplit {
            traveler_id: s.traveler_id.clone(),
            share_minor: s.share_minor,
            weight: s.weight,
        })
        .collect()
}

fn splits_to_input(splits: &[TripExpenseSplit]) -> Vec<TripExpenseSplitInput> {
    splits
        .iter()
        .map(|s| TripExpenseSplitInput {
            traveler_id: s.traveler_id.clone(),
            share_minor: s.share_minor,
            weight: s.weight,
        })
        .collect()
}

impl Store {
    /// Lists all expenses of a `Trip` with splits attached, ordered by
    /// `(expense_date, created_at, id)`, read in one snapshot: each expense with the splits
    /// it has at that moment.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`.
    pub async fn list_trip_expenses(
        &self,
        container_id: &str,
    ) -> Result<Vec<TripExpense>, StoreError> {
        self.read_snapshot(async |snapshot| {
            let scope = snapshot.scope();
            require_trip_container(scope, container_id).await?;
            read_expenses(scope, container_id).await
        })
        .await
    }

    /// Creates a new expense and its splits inside a single transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `container_id` is not a `Trip`, or
    /// [`StoreError::Refused`] if any field or traveler reference is invalid.
    pub async fn create_trip_expense(
        &self,
        container_id: &str,
        input: &NewTripExpense,
    ) -> Result<TripExpense, StoreError> {
        input.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            ensure_room(scope, container_id, TripList::Expenses).await?;
            let splits = if input.split_mode == TripExpenseSplitMode::AllActiveOnDate {
                Vec::new()
            } else {
                splits_from_input(&input.splits)
            };
            verify_expense_travelers(
                scope,
                container_id,
                input.paid_by_traveler_id.as_deref(),
                &splits,
            )
            .await?;
            let now = scope.now_millis();
            let expense = TripExpense {
                id: new_id(),
                container_id: container_id.to_owned(),
                expense_date: input.expense_date.clone(),
                category: input.category,
                title: input.title.trim().to_owned(),
                paid_by_traveler_id: input.paid_by_traveler_id.clone(),
                amount_minor: input.amount_minor,
                currency: input.currency.trim().to_ascii_uppercase(),
                split_mode: input.split_mode,
                splits,
                notes: input.notes.clone(),
                file_ids: input.file_ids.clone(),
                created_at: now,
                updated_at: now,
            };
            let stored = insert_expense_with_splits(scope, &expense).await?;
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

    /// Patches an existing expense and (when supplied) replaces its splits atomically.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or expense is missing, or
    /// [`StoreError::Refused`] if the patch names `amount_minor`, `split_mode` or `splits`
    /// and the resulting split configuration is invalid, or names a payer or a sharer who
    /// is not a traveler of the trip.
    pub async fn patch_trip_expense(
        &self,
        container_id: &str,
        expense_id: &str,
        patch: &TripExpensePatch,
    ) -> Result<TripExpense, StoreError> {
        patch.validate()?;
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sel = scope.sql([
                "SELECT ",
                EXPENSE_COLUMNS,
                " FROM trip_expenses WHERE id = ",
            ]);
            sel.bind(Id(expense_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            let Some(ExpenseRow(mut current)) = scope.first(sel).await? else {
                return Err(StoreError::not_found("expense"));
            };
            let mut sp_sql = scope.sql(
                "SELECT expense_id, traveler_id, share_minor, weight FROM trip_expense_splits \
                 WHERE expense_id = ",
            );
            sp_sql
                .bind(Id(expense_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            current.splits = scope
                .all::<Vec<_>, SplitRow>(sp_sql)
                .await?
                .into_iter()
                .map(|r| r.split)
                .collect();

            apply_expense_patch(&mut current, patch);

            // The shares are checked when the patch changes what they divide: a title or a
            // note is still editable once a traveler the splits named has been deleted.
            let splits_changed = patch.amount_minor.is_some()
                || patch.split_mode.is_some()
                || patch.splits.is_some();
            if splits_changed {
                let mut refused = Refusals::new();
                let inputs = splits_to_input(&current.splits);
                validate_expense_splits(
                    &mut refused,
                    current.split_mode,
                    current.amount_minor,
                    &inputs,
                );
                refused.into_result()?;
            }
            verify_expense_travelers(
                scope,
                container_id,
                current.paid_by_traveler_id.as_deref(),
                &current.splits,
            )
            .await?;

            let now = scope.now_millis();
            let stored = update_expense_row(scope, &current, now).await?;
            if patch.file_ids.is_some() {
                put_record_files(
                    scope,
                    container_id,
                    expense_id,
                    &stored.file_ids,
                    Attach::Checked,
                )
                .await?;
            }
            Ok(stored)
        })
        .await
    }

    /// Deletes an expense (and cascades its split rows).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the trip or expense does not exist.
    pub async fn delete_trip_expense(
        &self,
        container_id: &str,
        expense_id: &str,
    ) -> Result<(), StoreError> {
        self.transaction(async |scope| {
            lock_trip_container(scope, container_id).await?;
            let mut sql = scope.sql("DELETE FROM trip_expenses WHERE id = ");
            sql.bind(Id(expense_id))
                .push_bind(" AND container_id = ", Id(container_id))
                .push_bind(" AND org_id = ", scope.org()?);
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found("expense"));
            }
            put_record_files(scope, container_id, expense_id, &[], Attach::Checked).await
        })
        .await
    }
}

fn apply_expense_patch(current: &mut TripExpense, patch: &TripExpensePatch) {
    if let Some(v) = &patch.expense_date {
        current.expense_date.clone_from(v);
    }
    if let Some(v) = patch.category {
        current.category = v;
    }
    if let Some(v) = &patch.title {
        v.trim().clone_into(&mut current.title);
    }
    if let Some(v) = &patch.paid_by_traveler_id {
        current.paid_by_traveler_id.clone_from(v);
    }
    if let Some(v) = patch.amount_minor {
        current.amount_minor = v;
    }
    if let Some(v) = &patch.currency {
        current.currency = v.trim().to_ascii_uppercase();
    }
    if let Some(v) = patch.split_mode {
        current.split_mode = v;
    }
    if let Some(v) = &patch.splits {
        current.splits = splits_from_input(v);
    }
    if current.split_mode == TripExpenseSplitMode::AllActiveOnDate {
        current.splits.clear();
    }
    if let Some(v) = &patch.notes {
        current.notes.clone_from(v);
    }
    if let Some(v) = &patch.file_ids {
        current.file_ids.clone_from(v);
    }
}

async fn update_expense_row(
    scope: &mut Scope<'_>,
    current: &TripExpense,
    now: i64,
) -> Result<TripExpense, StoreError> {
    let mut upd = scope.sql("UPDATE trip_expenses SET expense_date = ");
    upd.bind(&current.expense_date)
        .push_bind(", category = ", current.category.as_str())
        .push_bind(", title = ", &current.title)
        .push_bind(
            ", paid_by_traveler_id = ",
            OptId(current.paid_by_traveler_id.as_deref().unwrap_or("")),
        )
        .push_bind(", amount_minor = ", current.amount_minor)
        .push_bind(", currency = ", &current.currency)
        .push_bind(", split_mode = ", current.split_mode.as_str())
        .push_bind(", notes = ", &current.notes)
        .push_bind(", file_ids_json = ", Param::jsonb(&current.file_ids)?)
        .push_bind(", updated_at = ", Time(now))
        .push_bind(" WHERE id = ", Id(&current.id))
        .push_bind(" AND container_id = ", Id(&current.container_id))
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" RETURNING ")
        .push(EXPENSE_COLUMNS);
    let mut stored = scope
        .first::<ExpenseRow>(upd)
        .await?
        .ok_or_else(|| StoreError::not_found("expense"))?
        .0;
    stored.splits =
        replace_splits(scope, &current.container_id, &current.id, &current.splits).await?;
    Ok(stored)
}
