//! Keyset-paginated queries and inspection sign-off for the three immutable legal
//! registers (`operator_audit_log`, `admin_privilege_log`, `privacy_destruction_log`).

use fvoci_model::{
    AdminPrivilegeChannel, AdminPrivilegeEntry, AdminPrivilegePage, OperatorAuditChannel,
    OperatorAuditEntry, OperatorAuditInspectResult, OperatorAuditOutcome, OperatorAuditPage,
    PrivacyDestructionChannel, PrivacyDestructionEntry, PrivacyDestructionKind,
    PrivacyDestructionPage,
};

use super::{AuditListScope, NewOperatorAudit, RegisterQuery, record_operator_audit_in_tx};
use crate::db::{Id, Row, Scope, Time};
use crate::error::StoreError;

pub(super) async fn list_audit(
    scope: &mut Scope<'_>,
    query: RegisterQuery<'_>,
    filter: AuditListScope,
) -> Result<OperatorAuditPage, StoreError> {
    let limit = query.clamped_limit();
    let fetch = i64::try_from(limit + 1).unwrap_or(201);
    let cursor = cursor_time(scope, "operator_audit_log", query.before).await?;
    if query.before.is_some() && cursor.is_none() {
        return Ok(OperatorAuditPage {
            entries: Vec::new(),
            next_before: None,
        });
    }
    let mut sql = scope.sql(
        "SELECT id, actor_user_id, actor_channel, client_ip, user_agent, action, \
         subject_user_id, target_org_id, reason, outcome, detail, created_at, \
         inspected_at, inspected_by \
         FROM operator_audit_log WHERE 1 = 1",
    );
    if filter == AuditListScope::UninspectedOnly {
        sql.push(" AND inspected_at IS NULL");
    }
    if let Some((ts, id)) = cursor {
        sql.push_bind(" AND (created_at < ", Time(ts))
            .push_bind(" OR (created_at = ", Time(ts))
            .push_bind(" AND id < ", Id(&id))
            .push("))");
    }
    sql.push_bind(" ORDER BY created_at DESC, id DESC LIMIT ", fetch);
    let mut entries = scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(operator_audit_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    let next_before = trim_page(&mut entries, limit, |entry| entry.id.clone());
    Ok(OperatorAuditPage {
        entries,
        next_before,
    })
}

pub(super) async fn inspect_audit(
    scope: &mut Scope<'_>,
    actor_user_id: &str,
    up_to_id: &str,
    now: i64,
    audit_entry: &NewOperatorAudit<'_>,
) -> Result<OperatorAuditInspectResult, StoreError> {
    let Some((ts, id)) = cursor_time(scope, "operator_audit_log", Some(up_to_id)).await? else {
        return Err(StoreError::not_found("operator audit entry"));
    };
    let mut update = scope.sql("UPDATE operator_audit_log SET inspected_at = ");
    update
        .bind(Time(now))
        .push_bind(", inspected_by = ", Id(actor_user_id))
        .push(" WHERE inspected_at IS NULL AND (created_at < ")
        .bind(Time(ts))
        .push_bind(" OR (created_at = ", Time(ts))
        .push_bind(" AND id <= ", Id(&id))
        .push("))");
    let inspected_count = scope.execute(update).await?;
    record_operator_audit_in_tx(scope, audit_entry).await?;
    Ok(OperatorAuditInspectResult {
        inspected_count,
        inspected_at: now,
    })
}

pub(super) async fn list_privileges(
    scope: &mut Scope<'_>,
    query: RegisterQuery<'_>,
) -> Result<AdminPrivilegePage, StoreError> {
    let limit = query.clamped_limit();
    let fetch = i64::try_from(limit + 1).unwrap_or(201);
    let cursor = cursor_time(scope, "admin_privilege_log", query.before).await?;
    if query.before.is_some() && cursor.is_none() {
        return Ok(AdminPrivilegePage {
            entries: Vec::new(),
            next_before: None,
        });
    }
    let mut sql = scope.sql(
        "SELECT id, actor_user_id, actor_channel, target_user_id, granted, reason, \
         client_ip, created_at FROM admin_privilege_log WHERE 1 = 1",
    );
    if let Some((ts, id)) = cursor {
        sql.push_bind(" AND (created_at < ", Time(ts))
            .push_bind(" OR (created_at = ", Time(ts))
            .push_bind(" AND id < ", Id(&id))
            .push("))");
    }
    sql.push_bind(" ORDER BY created_at DESC, id DESC LIMIT ", fetch);
    let mut entries = scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(admin_privilege_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    let next_before = trim_page(&mut entries, limit, |entry| entry.id.clone());
    Ok(AdminPrivilegePage {
        entries,
        next_before,
    })
}

pub(super) async fn list_destructions(
    scope: &mut Scope<'_>,
    query: RegisterQuery<'_>,
) -> Result<PrivacyDestructionPage, StoreError> {
    let limit = query.clamped_limit();
    let fetch = i64::try_from(limit + 1).unwrap_or(201);
    let cursor = cursor_time(scope, "privacy_destruction_log", query.before).await?;
    if query.before.is_some() && cursor.is_none() {
        return Ok(PrivacyDestructionPage {
            entries: Vec::new(),
            next_before: None,
        });
    }
    let mut sql = scope.sql(
        "SELECT id, subject_ref, kind, actor_channel, actor_user_id, reason, \
         destroyed_items, created_at FROM privacy_destruction_log WHERE 1 = 1",
    );
    if let Some((ts, id)) = cursor {
        sql.push_bind(" AND (created_at < ", Time(ts))
            .push_bind(" OR (created_at = ", Time(ts))
            .push_bind(" AND id < ", Id(&id))
            .push("))");
    }
    sql.push_bind(" ORDER BY created_at DESC, id DESC LIMIT ", fetch);
    let mut entries = scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(privacy_destruction_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    let next_before = trim_page(&mut entries, limit, |entry| entry.id.clone());
    Ok(PrivacyDestructionPage {
        entries,
        next_before,
    })
}

async fn cursor_time(
    scope: &mut Scope<'_>,
    table: &'static str,
    cursor_id: Option<&str>,
) -> Result<Option<(i64, String)>, StoreError> {
    let Some(before) = cursor_id else {
        return Ok(None);
    };
    if !fvoci_model::is_id(before) {
        return Ok(None);
    }
    let mut sql = scope.sql(["SELECT created_at, id FROM ", table, " WHERE id = "]);
    sql.bind(Id(before));
    match scope.fetch_optional(sql).await? {
        Some(row) => Ok(Some((row.time(0)?, row.id(1)?))),
        None => Ok(None),
    }
}

fn trim_page<T>(items: &mut Vec<T>, limit: usize, id_of: impl Fn(&T) -> String) -> Option<String> {
    if items.len() > limit {
        items.truncate(limit);
        items.last().map(id_of)
    } else {
        None
    }
}

fn operator_audit_from_row(row: &Row) -> Result<OperatorAuditEntry, StoreError> {
    let actor_user_id = row.id(1)?;
    let subject_user_id = row.id(6)?;
    let target_org_id = row.id(7)?;
    let inspected_by = row.id(13)?;
    Ok(OperatorAuditEntry {
        id: row.id(0)?,
        actor_user_id: (!actor_user_id.is_empty()).then_some(actor_user_id),
        actor_channel: row
            .text(2)?
            .parse::<OperatorAuditChannel>()
            .map_err(|error| StoreError::Corrupt {
                column: "actor_channel",
                reason: error.to_string(),
            })?,
        client_ip: row.text(3)?,
        user_agent: row.text(4)?,
        action: row.text(5)?,
        subject_user_id: (!subject_user_id.is_empty()).then_some(subject_user_id),
        target_org_id: (!target_org_id.is_empty()).then_some(target_org_id),
        reason: row.text(8)?,
        outcome: row
            .text(9)?
            .parse::<OperatorAuditOutcome>()
            .map_err(|error| StoreError::Corrupt {
                column: "outcome",
                reason: error.to_string(),
            })?,
        detail: row.json(10, "detail")?,
        created_at: row.time(11)?,
        inspected_at: row.opt_time(12)?,
        inspected_by: (!inspected_by.is_empty()).then_some(inspected_by),
    })
}

fn admin_privilege_from_row(row: &Row) -> Result<AdminPrivilegeEntry, StoreError> {
    let actor_user_id = row.id(1)?;
    Ok(AdminPrivilegeEntry {
        id: row.id(0)?,
        actor_user_id: (!actor_user_id.is_empty()).then_some(actor_user_id),
        actor_channel: row
            .text(2)?
            .parse::<AdminPrivilegeChannel>()
            .map_err(|error| StoreError::Corrupt {
                column: "actor_channel",
                reason: error.to_string(),
            })?,
        target_user_id: row.id(3)?,
        granted: row.bool(4)?,
        reason: row.text(5)?,
        client_ip: row.text(6)?,
        created_at: row.time(7)?,
    })
}

fn privacy_destruction_from_row(row: &Row) -> Result<PrivacyDestructionEntry, StoreError> {
    let actor_user_id = row.id(4)?;
    Ok(PrivacyDestructionEntry {
        id: row.id(0)?,
        subject_ref: row.text(1)?,
        kind: row
            .text(2)?
            .parse::<PrivacyDestructionKind>()
            .map_err(|error| StoreError::Corrupt {
                column: "kind",
                reason: error.to_string(),
            })?,
        actor_channel: row
            .text(3)?
            .parse::<PrivacyDestructionChannel>()
            .map_err(|error| StoreError::Corrupt {
                column: "actor_channel",
                reason: error.to_string(),
            })?,
        actor_user_id: (!actor_user_id.is_empty()).then_some(actor_user_id),
        reason: row.text(5)?,
        destroyed_items: row.json(6, "destroyed_items")?,
        created_at: row.time(7)?,
    })
}
