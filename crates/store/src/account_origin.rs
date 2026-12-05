//! How an account came to be (`users.origin`), and where its data came from
//! ([`CollectionSource`]), as PIPA Article 20 asks a server to tell its person.
//!
//! The origin is written once, in the transaction that stores the account, with the
//! name its organization had then (`users.origin_org_name`), and read with the
//! identities its person tied at an organization's provider, each with the name that
//! organization had when it was tied (`user_identities.org_name`): a source stays what
//! it was when the data was collected, whatever the organization is called or whether
//! it is there later. Erasing the account forgets which organization it came from and
//! when (`account_erasure`).

use fvoci_model::{AccountOrigin, CollectionSource, ConsentSource};

use crate::db::{Id, OptTime, Scope, Sql};
use crate::error::StoreError;

/// The most identities of one account read for its sources: one per provider it signed
/// in through, so far fewer in practice.
const SOURCES_LIMIT: i64 = 1_000;

/// How an account is being made, for [`crate::accounts::insert_account_from`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Its person signs up, giving their address themselves.
    Direct,
    /// Its person joins through a link and gives their address themselves: a direct
    /// account, whose consent was collected where the link was accepted.
    Linked,
    /// Its person accepts a link of the scope's organization made at `invited_at` for
    /// their address alone, which a person of the organization entered, or confirms a
    /// registration begun through one.
    Invitation {
        /// When the link was made, in milliseconds since the Unix epoch.
        invited_at: i64,
    },
    /// Its person signs in for the first time through the provider of the scope's
    /// organization.
    Oidc,
}

impl Origin {
    /// How an account at `email` made by accepting `link` came to be: through an
    /// invitation if the link was made for that address, which a person of the
    /// organization entered (the link a mailed guest link made for each recipient);
    /// otherwise its person gave their address themselves, as they do for a link for
    /// anyone or one mailed to another address.
    pub(crate) fn of_link(link: &fvoci_model::Invitation, email: &str) -> Self {
        // Addresses are ASCII (`fvoci_model::is_email_valid`), and folded as `lower()` folds.
        let entered = link
            .recipient
            .as_deref()
            .is_some_and(|recipient| recipient.eq_ignore_ascii_case(email));
        if entered {
            Self::Invitation {
                invited_at: link.created_at,
            }
        } else {
            Self::Linked
        }
    }

    /// The kind kept in `users.origin`.
    const fn kind(self) -> AccountOrigin {
        match self {
            Self::Direct | Self::Linked => AccountOrigin::Direct,
            Self::Invitation { .. } => AccountOrigin::Invitation,
            Self::Oidc => AccountOrigin::Oidc,
        }
    }

    /// Where the consent given while the account is made was collected.
    pub(crate) const fn consent_source(self) -> ConsentSource {
        match self {
            Self::Invitation { .. } | Self::Linked => ConsentSource::InviteAccept,
            Self::Direct | Self::Oidc => ConsentSource::Signup,
        }
    }
}

/// Writes down how the account `user_id`, stored by this transaction, came to be: a
/// direct one is what the row says already; any other names the scope's organization,
/// as it is called now.
///
/// # Errors
///
/// Returns [`StoreError::NoOrganization`] for an origin other than a direct one under no
/// organization, and [`StoreError::Database`] if the statement fails.
pub(crate) async fn record(
    scope: &mut Scope<'_>,
    user_id: &str,
    origin: Origin,
) -> Result<(), StoreError> {
    if matches!(origin, Origin::Direct | Origin::Linked) {
        return Ok(());
    }
    let org_id = scope.org_id().ok_or(StoreError::NoOrganization)?;
    let invited_at = match origin {
        Origin::Invitation { invited_at } => Some(invited_at),
        Origin::Direct | Origin::Linked | Origin::Oidc => None,
    };
    let mut sql = scope.sql("UPDATE users SET origin = ");
    sql.bind(origin.kind().as_str())
        .push(", origin_org_name = ");
    push_org_name(&mut sql, Some(&org_id));
    sql.push_bind(", origin_at = ", OptTime(invited_at))
        .push_bind(" WHERE id = ", Id(user_id));
    scope.execute(sql).await?;
    Ok(())
}

/// Pushes the name the organization `org_id` has now, as a value of a statement: none
/// under no organization.
pub(crate) fn push_org_name(sql: &mut Sql, org_id: Option<&str>) {
    match org_id {
        Some(org_id) => {
            sql.push_bind("(SELECT name FROM organizations WHERE id = ", Id(org_id))
                .push(")");
        }
        None => {
            sql.push("NULL");
        }
    }
}

/// Where the data of the account `user_id` came from, oldest first: how it was made,
/// and each identity tied to it at an organization's provider. An account a provider
/// made whose identity is no longer tied still names that provider's organization:
/// what the provider gave may be in the account still. Nothing for an account that is
/// not there.
pub(crate) async fn read_sources(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<Vec<CollectionSource>, StoreError> {
    let mut sql = scope.sql(
        "SELECT origin, created_at, origin_at, origin_org_name FROM users \
         WHERE erased_at IS NULL AND id = ",
    );
    sql.bind(Id(user_id));
    let Some(row) = scope.fetch_optional(sql).await? else {
        return Ok(Vec::new());
    };
    let origin: AccountOrigin =
        row.text(0)?
            .parse()
            .map_err(
                |error: fvoci_model::ParseComplianceValueError| StoreError::Corrupt {
                    column: "users.origin",
                    reason: error.to_string(),
                },
            )?;
    let created_at = row.time(1)?;
    let origin_org = row.opt_text(3)?.filter(|name| !name.is_empty());
    let identities = read_identities(scope, user_id).await?;
    let mut sources = Vec::with_capacity(identities.len() + 1);
    match origin {
        AccountOrigin::Direct => sources.push(CollectionSource::direct(created_at)),
        AccountOrigin::Invitation => {
            let invited_at = row.opt_time(2)?.unwrap_or(created_at);
            sources.push(CollectionSource::invitation(origin_org, invited_at));
        }
        AccountOrigin::Oidc => {
            // The identity that made the account, while it is tied, tells the same
            // source: it is tied in the transaction that makes the account, at the
            // account's own time (`oidc::admit`), and an identity tied later never is.
            // Another identity of an organization of the same name is not it.
            if !identities
                .iter()
                .any(|identity| identity.tied_at == created_at)
            {
                sources.push(CollectionSource::oidc(None, origin_org, created_at));
            }
        }
    }
    sources.extend(identities.into_iter().map(|identity| {
        CollectionSource::oidc(
            Some(identity.issuer),
            identity.organization,
            identity.tied_at,
        )
    }));
    sources.sort_by_key(|source| (source.first_at(), kind_order(source)));
    Ok(sources)
}

/// The order of the kinds among sources of one time: the account, then what came with
/// it.
const fn kind_order(source: &CollectionSource) -> u8 {
    match source {
        CollectionSource::Direct(_) => 0,
        CollectionSource::Invitation(_) => 1,
        CollectionSource::Oidc(_) => 2,
    }
}

/// An identity tied to the account, with the name the organization whose provider it
/// is had when it was tied.
struct TiedIdentity {
    issuer: String,
    organization: Option<String>,
    tied_at: i64,
}

async fn read_identities(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<Vec<TiedIdentity>, StoreError> {
    let mut sql =
        scope.sql("SELECT issuer, org_name, created_at FROM user_identities WHERE user_id = ");
    sql.bind(Id(user_id))
        .push_bind(" ORDER BY created_at, issuer LIMIT ", SOURCES_LIMIT);
    scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| {
            Ok(TiedIdentity {
                issuer: row.text(0)?,
                organization: row.opt_text(1)?.filter(|name| !name.is_empty()),
                tied_at: row.time(2)?,
            })
        })
        .collect()
}
