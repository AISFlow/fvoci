//! Organization-level Google Maps Platform BYOK settings (`org_geo_settings`).
//!
//! Symmetric to [`crate::org_ai`]: one row per organization (none until first configured).
//! The store holds only the AES-256-GCM ciphertext (`encrypted_api_key`) sealed by the
//! server and a masked trailing hint (`key_hint`); plaintext keys never reach SQL or logs.

use fvoci_model::AuditAction;

use crate::Store;
use crate::audit::{self, AuditEntry};
use crate::db::{FromRow, OptId, Param, Row, Scope, Time};
use crate::error::StoreError;
use crate::org_admin::held_by_admin;

/// Columns read by [`OrgGeoSettings::from_row`].
const COLUMNS: &str = "enabled, encrypted_api_key, key_hint, updated_at, updated_by";

/// Stored Google Maps Platform BYOK configuration for one organization.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct OrgGeoSettings {
    /// Whether Google Maps Platform proxy calls are enabled for this organization.
    pub enabled: bool,
    /// Organization's own Google Maps API key sealed with AES-256-GCM, or `None`.
    pub encrypted_api_key: Option<String>,
    /// Trailing masked hint (e.g. `"…1a2b"`), or empty when no BYOK key is stored.
    pub key_hint: String,
    /// Last modification timestamp in milliseconds since Unix epoch (`0` if never saved).
    pub updated_at: i64,
    /// Administrator who last modified these settings, if still present.
    pub updated_by: Option<String>,
}

impl std::fmt::Debug for OrgGeoSettings {
    /// Redacts the sealed ciphertext and hint, reporting only whether a key is stored.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrgGeoSettings")
            .field("enabled", &self.enabled)
            .field("has_api_key", &self.encrypted_api_key.is_some())
            .field("updated_at", &self.updated_at)
            .finish_non_exhaustive()
    }
}

impl FromRow for OrgGeoSettings {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        let updated_by = row.id(4)?;
        Ok(Self {
            enabled: row.bool(0)?,
            encrypted_api_key: row.opt_text(1)?,
            key_hint: row.text(2)?,
            updated_at: row.time(3)?,
            updated_by: (!updated_by.is_empty()).then_some(updated_by),
        })
    }
}

/// How an update mutates the organization's stored Google Maps API key.
#[derive(Clone, PartialEq, Eq)]
pub enum GeoApiKeyChange {
    /// Keep the stored sealed key (or keep none).
    Keep,
    /// Store a newly sealed key and its masked trailing hint.
    Set {
        /// AES-256-GCM sealed ciphertext produced by the server.
        sealed: String,
        /// Masked trailing hint shown to organization administrators.
        hint: String,
    },
    /// Remove any stored BYOK key.
    Clear,
}

impl std::fmt::Debug for GeoApiKeyChange {
    /// Never prints ciphertext or hint.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Keep => "Keep",
            Self::Set { .. } => "Set(..)",
            Self::Clear => "Clear",
        })
    }
}

/// Complete change payload for `PUT /api/v1/org/{orgId}/geo-settings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrgGeoChange {
    /// Whether Google Maps Platform proxy features are enabled for this organization.
    pub enabled: bool,
    /// How the organization's BYOK key changes.
    pub api_key: GeoApiKeyChange,
}

impl Store {
    /// Reads the organization's stored Google Maps Platform settings, returning defaults
    /// when none have been configured yet.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the handle is unscoped, or
    /// [`StoreError::Database`] if the query fails.
    pub async fn org_geo_settings(&self) -> Result<OrgGeoSettings, StoreError> {
        self.with_conn(async |scope| Ok(read(scope).await?.unwrap_or_default()))
            .await
    }

    /// Saves `change` for the handle's organization as administrator `actor_id` and
    /// writes an [`AuditAction::OrgGeoUpdated`] entry naming only changed fields (never
    /// the key itself).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `actor_id` is no longer an org admin,
    /// [`StoreError::NoOrganization`] if unscoped, or [`StoreError::Database`] on failure.
    pub async fn put_org_geo_settings(
        &self,
        change: &OrgGeoChange,
        actor_id: &str,
    ) -> Result<OrgGeoSettings, StoreError> {
        self.transaction(async |scope| {
            held_by_admin(scope, actor_id).await?;
            let existing = read(scope).await?;
            let before = existing.clone().unwrap_or_default();
            let mut changed = changed_names(&before, change);
            if existing.is_none() && changed.is_empty() {
                changed.push("enabled");
            }
            if changed.is_empty() {
                return Ok(before);
            }
            let (sealed, hint) = match &change.api_key {
                GeoApiKeyChange::Keep => {
                    (before.encrypted_api_key.clone(), before.key_hint.clone())
                }
                GeoApiKeyChange::Set { sealed, hint } => (Some(sealed.clone()), hint.clone()),
                GeoApiKeyChange::Clear => (None, String::new()),
            };
            let now = scope.now_millis();
            let mut sql = scope.sql([
                "INSERT INTO org_geo_settings (org_id, ",
                COLUMNS,
                ") VALUES (",
            ]);
            sql.bind(scope.org()?)
                .push_bind(", ", change.enabled)
                .push_bind(", ", Param::OptText(sealed))
                .push_bind(", ", hint)
                .push_bind(", ", Time(now))
                .push_bind(", ", OptId(actor_id))
                .push(
                    ") ON CONFLICT (org_id) DO UPDATE SET enabled = excluded.enabled, \
                     encrypted_api_key = excluded.encrypted_api_key, \
                     key_hint = excluded.key_hint, updated_at = excluded.updated_at, \
                     updated_by = excluded.updated_by RETURNING ",
                )
                .push(COLUMNS);
            let stored: OrgGeoSettings = scope
                .first(sql)
                .await?
                .ok_or_else(|| StoreError::not_found("organization"))?;
            let org_id = scope.org_id().unwrap_or_default();
            let entry = AuditEntry::new("", actor_id, AuditAction::OrgGeoUpdated, &org_id)
                .with_detail(&changed.join(","));
            audit::record_entry(scope, &entry).await?;
            Ok(stored)
        })
        .await
    }

    /// Removes the organization's `org_geo_settings` row (clearing any BYOK key and
    /// disabling overrides) and records an [`AuditAction::OrgGeoUpdated`] audit entry.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `actor_id` is not an org admin,
    /// [`StoreError::NoOrganization`] if unscoped, or [`StoreError::Database`] on failure.
    pub async fn delete_org_geo_settings(
        &self,
        actor_id: &str,
    ) -> Result<OrgGeoSettings, StoreError> {
        self.transaction(async |scope| {
            held_by_admin(scope, actor_id).await?;
            let before = read(scope).await?;
            if before.is_none() {
                return Ok(OrgGeoSettings::default());
            }
            let mut sql = scope.sql("DELETE FROM org_geo_settings WHERE org_id = ");
            sql.bind(scope.org()?);
            scope.execute(sql).await?;
            let org_id = scope.org_id().unwrap_or_default();
            let entry = AuditEntry::new("", actor_id, AuditAction::OrgGeoUpdated, &org_id)
                .with_detail("deleted");
            audit::record_entry(scope, &entry).await?;
            Ok(OrgGeoSettings::default())
        })
        .await
    }
}

async fn read(scope: &mut Scope<'_>) -> Result<Option<OrgGeoSettings>, StoreError> {
    let mut sql = scope.sql(["SELECT ", COLUMNS, " FROM org_geo_settings WHERE org_id = "]);
    sql.bind(scope.org()?);
    scope.first(sql).await
}

fn changed_names(before: &OrgGeoSettings, change: &OrgGeoChange) -> Vec<&'static str> {
    let mut changed = Vec::new();
    if before.enabled != change.enabled {
        changed.push("enabled");
    }
    match change.api_key {
        GeoApiKeyChange::Set { .. } => changed.push("key_set"),
        GeoApiKeyChange::Clear if before.encrypted_api_key.is_some() => {
            changed.push("key_cleared");
        }
        GeoApiKeyChange::Keep | GeoApiKeyChange::Clear => {}
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_sealed_key_and_hint() {
        let settings = OrgGeoSettings {
            enabled: true,
            encrypted_api_key: Some("v1.supersecretciphertext".to_owned()),
            key_hint: "…9z8y".to_owned(),
            updated_at: 100,
            updated_by: None,
        };
        let set = GeoApiKeyChange::Set {
            sealed: "v1.supersecretciphertext".to_owned(),
            hint: "…9z8y".to_owned(),
        };
        let rendered = format!("{settings:?} {set:?}");
        assert!(
            !rendered.contains("supersecret"),
            "ciphertext must never appear in Debug: {rendered}"
        );
        assert!(
            !rendered.contains("9z8y"),
            "hint must not appear in Debug: {rendered}"
        );
    }
}
