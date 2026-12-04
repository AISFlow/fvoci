//! Persisted erasure initiator metadata on `users` (`erase_kind`, `erase_actor_channel`,
//! `erase_actor_user_id`), preserving who initiated an erasure across crash recovery.

use fvoci_model::{PrivacyDestructionChannel, PrivacyDestructionKind};

use super::Erasing;
use crate::db::{Id, Row, Scope};
use crate::error::StoreError;
use crate::operator_compliance::ErasureAudit;

/// Persisted origin of an account erasure, surviving process crashes between
/// [`crate::Store::begin_account_erasure_with_initiator`] and
/// [`crate::Store::finish_account_erasure_with_audit`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErasureInitiator {
    /// Whether the erasure was triggered by grace-period expiration or an operator.
    pub kind: PrivacyDestructionKind,
    /// Channel through which the erasure was initiated.
    pub actor_channel: PrivacyDestructionChannel,
    /// Operator account ID when initiated via `web_admin`, if any.
    pub actor_user_id: Option<String>,
}

impl ErasureInitiator {
    /// Default initiator metadata for [`Erasing`].
    #[must_use]
    pub const fn for_erasing(erasing: Erasing) -> Self {
        match erasing {
            Erasing::AfterTheWait => Self {
                kind: PrivacyDestructionKind::AccountErasedGrace,
                actor_channel: PrivacyDestructionChannel::Housekeeping,
                actor_user_id: None,
            },
            Erasing::AtOnce => Self {
                kind: PrivacyDestructionKind::AccountErasedOperator,
                actor_channel: PrivacyDestructionChannel::UnixSocket,
                actor_user_id: None,
            },
        }
    }

    /// Initiator metadata for an immediate erasure requested by a web administrator.
    #[must_use]
    pub fn operator_web(actor_user_id: impl Into<String>) -> Self {
        Self {
            kind: PrivacyDestructionKind::AccountErasedOperator,
            actor_channel: PrivacyDestructionChannel::WebAdmin,
            actor_user_id: Some(actor_user_id.into()),
        }
    }

    /// Reads persisted initiator metadata from columns `kind_col`, `channel_col`, `actor_col`.
    pub(super) fn from_row_at(
        row: &Row,
        kind_col: usize,
        channel_col: usize,
        actor_col: usize,
    ) -> Result<Option<Self>, StoreError> {
        let Some(kind_str) = row.opt_text(kind_col)? else {
            return Ok(None);
        };
        let Some(channel_str) = row.opt_text(channel_col)? else {
            return Ok(None);
        };
        let kind = kind_str
            .parse::<PrivacyDestructionKind>()
            .map_err(|error| StoreError::Corrupt {
                column: "erase_kind",
                reason: error.to_string(),
            })?;
        let actor_channel = channel_str
            .parse::<PrivacyDestructionChannel>()
            .map_err(|error| StoreError::Corrupt {
                column: "erase_actor_channel",
                reason: error.to_string(),
            })?;
        let actor_id = row.id(actor_col)?;
        Ok(Some(Self {
            kind,
            actor_channel,
            actor_user_id: (!actor_id.is_empty()).then_some(actor_id),
        }))
    }

    /// Reads the persisted initiator metadata for `user_id`, if any.
    pub(super) async fn read(
        scope: &mut Scope<'_>,
        user_id: &str,
    ) -> Result<Option<Self>, StoreError> {
        let mut sql = scope.sql(
            "SELECT erase_kind, erase_actor_channel, erase_actor_user_id \
             FROM users WHERE id = ",
        );
        sql.bind(Id(user_id));
        match scope.fetch_optional(sql).await? {
            Some(row) => Self::from_row_at(&row, 0, 1, 2),
            None => Ok(None),
        }
    }

    /// Produces an [`ErasureAudit`] using this persisted initiator metadata while
    /// keeping `fallback.personal_space_destroyed`.
    #[must_use]
    pub(super) fn override_audit<'a>(&'a self, fallback: ErasureAudit<'a>) -> ErasureAudit<'a> {
        ErasureAudit {
            kind: self.kind,
            actor_channel: self.actor_channel,
            actor_user_id: self.actor_user_id.as_deref(),
            personal_space_destroyed: fallback.personal_space_destroyed,
        }
    }
}
