//! What an organization's administrators set of the AI assistant: whether it is on,
//! the model, and the organization's own Anthropic API key as the server sealed it.
//! One row an organization (`org_ai_settings`), none until it is first set: an
//! organization without one has the assistant off. The store never sees the key
//! itself, only what the server sealed and the hint it shows of it.

use fvoci_model::AuditAction;

use crate::Store;
use crate::audit::{self, AuditEntry};
use crate::db::{FromRow, OptId, Param, Row, Scope, Time};
use crate::error::StoreError;
use crate::org_admin::held_by_admin;

/// The columns of the settings, in the order [`OrgAiSettings::from_row`] reads them.
const COLUMNS: &str = "enabled, provider, model, api_key_sealed, key_hint, updated_at, updated_by";

/// The provider the settings name: the one the table takes.
pub const AI_PROVIDER_ANTHROPIC: &str = "anthropic";

/// An organization's settings of the AI assistant, as they are stored.
#[derive(Clone, PartialEq, Eq)]
pub struct OrgAiSettings {
    /// Whether the members may use the assistant at all.
    pub enabled: bool,
    /// The provider: [`AI_PROVIDER_ANTHROPIC`].
    pub provider: String,
    /// The model the organization asks for; empty for the server's default.
    pub model: String,
    /// The organization's own API key as the server sealed it for the organization;
    /// `None` for none, when the server's key is used if it has one.
    pub sealed_api_key: Option<String>,
    /// What is shown of the key: its last characters behind an ellipsis; empty
    /// without one.
    pub key_hint: String,
    /// When they were last changed, in milliseconds since the Unix epoch; 0 for
    /// settings never stored.
    pub updated_at: i64,
    /// Who changed them last; `None` if nobody did, or their account is gone.
    pub updated_by: Option<String>,
}

impl Default for OrgAiSettings {
    /// What an organization has before anybody sets anything: the assistant off, the
    /// server's model, no key of its own.
    fn default() -> Self {
        Self {
            enabled: false,
            provider: AI_PROVIDER_ANTHROPIC.to_owned(),
            model: String::new(),
            sealed_api_key: None,
            key_hint: String::new(),
            updated_at: 0,
            updated_by: None,
        }
    }
}

impl std::fmt::Debug for OrgAiSettings {
    /// Leaves out the sealed key, saying only whether there is one.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrgAiSettings")
            .field("enabled", &self.enabled)
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("has_api_key", &self.sealed_api_key.is_some())
            .field("updated_at", &self.updated_at)
            .finish_non_exhaustive()
    }
}

impl FromRow for OrgAiSettings {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        let updated_by = row.id(6)?;
        Ok(Self {
            enabled: row.bool(0)?,
            provider: row.text(1)?,
            model: row.text(2)?,
            sealed_api_key: row.opt_text(3)?,
            key_hint: row.text(4)?,
            updated_at: row.time(5)?,
            updated_by: (!updated_by.is_empty()).then_some(updated_by),
        })
    }
}

/// What becomes of the organization's own key in a change of its settings.
#[derive(Clone, PartialEq, Eq)]
pub enum ApiKeyChange {
    /// It stays as it is stored, or none stays none.
    Keep,
    /// It becomes this one, sealed by the server, with the hint shown of it.
    Set {
        /// The key as the server sealed it for the organization.
        sealed: String,
        /// What is shown of it.
        hint: String,
    },
    /// It goes: the organization has none of its own.
    Clear,
}

impl std::fmt::Debug for ApiKeyChange {
    /// Names the change alone, never the sealed key or its hint.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Keep => "Keep",
            Self::Set { .. } => "Set(..)",
            Self::Clear => "Clear",
        })
    }
}

/// A change of an organization's settings of the AI assistant, whole: what is not
/// changed is given as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrgAiChange {
    /// Whether the assistant is on.
    pub enabled: bool,
    /// The model; empty for the server's default.
    pub model: String,
    /// What becomes of the organization's own key.
    pub api_key: ApiKeyChange,
}

impl Store {
    /// The settings of the AI assistant of the handle's organization; the defaults
    /// ([`OrgAiSettings::default`]) where none were ever stored.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the handle names none, and
    /// [`StoreError::Database`] if the query fails.
    pub async fn org_ai_settings(&self) -> Result<OrgAiSettings, StoreError> {
        self.with_conn(async |scope| Ok(read(scope).await?.unwrap_or_default()))
            .await
    }

    /// Stores `change` as the settings of the handle's organization, as `actor_id`,
    /// its administrator, makes it, and records what it changed
    /// (`org_ai_updated`, the names of what changed and never the key). A change that
    /// changes nothing writes nothing. The organization's row is held while the
    /// settings are read and written, so that two changes are made one after the
    /// other.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `actor_id` administers the organization no
    /// more, [`StoreError::NoOrganization`] if the handle names none, and
    /// [`StoreError::Database`] if a statement fails.
    pub async fn put_org_ai_settings(
        &self,
        change: &OrgAiChange,
        actor_id: &str,
    ) -> Result<OrgAiSettings, StoreError> {
        self.transaction(async |scope| {
            held_by_admin(scope, actor_id).await?;
            let before = read(scope).await?.unwrap_or_default();
            let changed = changed_names(&before, change);
            if changed.is_empty() {
                return Ok(before);
            }
            let (sealed, hint) = match &change.api_key {
                ApiKeyChange::Keep => (before.sealed_api_key.clone(), before.key_hint.clone()),
                ApiKeyChange::Set { sealed, hint } => (Some(sealed.clone()), hint.clone()),
                ApiKeyChange::Clear => (None, String::new()),
            };
            let now = scope.now_millis();
            let mut sql = scope.sql([
                "INSERT INTO org_ai_settings (org_id, ",
                COLUMNS,
                ") VALUES (",
            ]);
            sql.bind(scope.org()?)
                .push_bind(", ", change.enabled)
                .push_bind(", ", AI_PROVIDER_ANTHROPIC)
                .push_bind(", ", &change.model)
                .push_bind(", ", Param::OptText(sealed))
                .push_bind(", ", hint)
                .push_bind(", ", Time(now))
                .push_bind(", ", OptId(actor_id))
                .push(
                    ") ON CONFLICT (org_id) DO UPDATE SET enabled = excluded.enabled, \
                     model = excluded.model, api_key_sealed = excluded.api_key_sealed, \
                     key_hint = excluded.key_hint, updated_at = excluded.updated_at, \
                     updated_by = excluded.updated_by RETURNING ",
                )
                .push(COLUMNS);
            let stored: OrgAiSettings = scope
                .first(sql)
                .await?
                .ok_or_else(|| StoreError::not_found("organization"))?;
            let org_id = scope.org_id().unwrap_or_default();
            let entry = AuditEntry::new("", actor_id, AuditAction::OrgAiUpdated, &org_id)
                .with_detail(&changed.join(","));
            audit::record_entry(scope, &entry).await?;
            Ok(stored)
        })
        .await
    }
}

/// The settings of the transaction's organization, if they were ever stored.
async fn read(scope: &mut Scope<'_>) -> Result<Option<OrgAiSettings>, StoreError> {
    let mut sql = scope.sql(["SELECT ", COLUMNS, " FROM org_ai_settings WHERE org_id = "]);
    sql.bind(scope.org()?);
    scope.first(sql).await
}

/// The names of what `change` changes of `before`, in a fixed order, as the audit log
/// records them: `enabled`, `model`, and `key_set` or `key_cleared`. A key set anew is
/// a change even when it is sealed from the same text: the store cannot tell.
fn changed_names(before: &OrgAiSettings, change: &OrgAiChange) -> Vec<&'static str> {
    let mut changed = Vec::new();
    if before.enabled != change.enabled {
        changed.push("enabled");
    }
    if before.model != change.model {
        changed.push("model");
    }
    match change.api_key {
        ApiKeyChange::Set { .. } => changed.push("key_set"),
        ApiKeyChange::Clear if before.sealed_api_key.is_some() => changed.push("key_cleared"),
        ApiKeyChange::Keep | ApiKeyChange::Clear => {}
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change that leaves the assistant off with the server's model.
    fn off(api_key: ApiKeyChange) -> OrgAiChange {
        OrgAiChange {
            enabled: false,
            model: String::new(),
            api_key,
        }
    }

    #[test]
    fn what_a_change_changes_is_named_without_the_key() {
        let before = OrgAiSettings::default();
        let none: [&str; 0] = [];
        assert_eq!(changed_names(&before, &off(ApiKeyChange::Keep)), none);
        assert_eq!(
            changed_names(&before, &off(ApiKeyChange::Clear)),
            none,
            "no key to clear"
        );
        let set = ApiKeyChange::Set {
            sealed: "v1.sealed".to_owned(),
            hint: "…wxyz".to_owned(),
        };
        let on = OrgAiChange {
            enabled: true,
            model: "claude-opus-5-5".to_owned(),
            api_key: set.clone(),
        };
        assert_eq!(changed_names(&before, &on), ["enabled", "model", "key_set"]);
        let with_key = OrgAiSettings {
            sealed_api_key: Some("v1.sealed".to_owned()),
            ..OrgAiSettings::default()
        };
        assert_eq!(
            changed_names(&with_key, &off(ApiKeyChange::Clear)),
            ["key_cleared"]
        );
        let shown = format!("{with_key:?} {set:?}");
        assert!(!shown.contains("v1."), "{shown}");
        assert!(!shown.contains("wxyz"), "{shown}");
    }
}
