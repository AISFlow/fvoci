//! Per-user personal rows removed during `finish_account_erasure`.

use super::UNLIKE_ANY;
use crate::db::{Id, Scope};
use crate::error::StoreError;
use crate::link_locks;
use crate::operator_compliance::{self, ErasedCounts};

/// The tables of what is a person's alone, and the column that names them: what goes
/// when their account is erased, whichever organization a row is of. An upload that
/// was open is not among them: nobody sends its parts any more, and its clean-up needs
/// the row to throw away what was sent (`uploads.rs`).
///
/// `meeting_attendance` and `course_meetings` (`presenter_id`, `host_id`) are intentionally
/// excluded: shared study meeting history stays under the erased user's tombstone identifier.
const PERSONAL_DELETES: [&str; 24] = [
    "DELETE FROM notifications WHERE recipient_id = ",
    "DELETE FROM notification_outbox WHERE recipient_id = ",
    "DELETE FROM due_reminder_sent WHERE user_id = ",
    "DELETE FROM card_assignees WHERE user_id = ",
    "DELETE FROM time_entries WHERE user_id = ",
    "DELETE FROM user_identities WHERE user_id = ",
    "DELETE FROM user_consent_log WHERE user_id = ",
    "DELETE FROM email_changes WHERE user_id = ",
    "DELETE FROM email_reverts WHERE user_id = ",
    "DELETE FROM sessions WHERE user_id = ",
    "DELETE FROM api_tokens WHERE user_id = ",
    "DELETE FROM calendar_feed_tokens WHERE user_id = ",
    "DELETE FROM user_settings WHERE user_id = ",
    "DELETE FROM user_client_state WHERE user_id = ",
    "DELETE FROM password_resets WHERE user_id = ",
    "DELETE FROM subscriptions WHERE user_id = ",
    "DELETE FROM reactions WHERE user_id = ",
    "DELETE FROM category_containers WHERE user_id = ",
    "DELETE FROM categories WHERE user_id = ",
    "DELETE FROM favorites WHERE user_id = ",
    "DELETE FROM unit_progress WHERE user_id = ",
    "DELETE FROM exam_scores WHERE user_id = ",
    "DELETE FROM unit_reviews WHERE user_id = ",
    "DELETE FROM unit_notes WHERE user_id = ",
];

pub(super) async fn delete_personal_rows(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<ErasedCounts, StoreError> {
    let mut counts = ErasedCounts::default();
    for delete in PERSONAL_DELETES {
        let mut sql = scope.sql(delete);
        sql.bind(Id(user_id));
        let removed = scope.execute(sql).await?;
        if delete.contains("user_identities") {
            counts.identities = removed;
        } else if delete.contains("sessions") {
            counts.sessions = removed;
        } else if delete.contains("api_tokens") {
            counts.tokens = removed;
        } else if delete.contains("user_consent_log") {
            counts.consents = removed;
        }
    }
    Ok(counts)
}

/// Takes the account out of the record of the yearly notices it was sent (PIPA Article
/// 20-2): each keeps its year, its policy's version and when it was sent, as proof for
/// three years, and names the account by the digest the privacy destruction log names
/// it by. The account is being erased: the record's trigger lets this change alone.
pub(super) async fn de_identify_notices(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<(), StoreError> {
    let subject_ref = operator_compliance::subject_ref_hash("account", user_id);
    let mut sql = scope.sql("UPDATE user_privacy_notice_log SET user_id = NULL, subject_ref = ");
    sql.bind(subject_ref.as_str())
        .push_bind(" WHERE user_id = ", Id(user_id));
    scope.execute(sql).await?;
    Ok(())
}

/// The address of the account that is its own (`users.email`), as a list: none for an
/// account that is not there, or has none left. What a provider gave for an identity of
/// the account is the provider's word, checked by nobody: it may be somebody else's
/// address, and nothing mailed to it is touched. The identities go with their rows.
pub(super) async fn addresses_of(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<Vec<String>, StoreError> {
    let mut sql = scope.sql("SELECT email FROM users WHERE id = ");
    sql.bind(Id(user_id));
    let mut addresses = Vec::new();
    for row in scope.fetch_all(sql).await? {
        let address = row.text(0)?;
        if !address.is_empty() {
            addresses.push(address);
        }
    }
    Ok(addresses)
}

/// Holds the row of each organization that has a link mailed to one of the addresses,
/// in the order of their identifiers: the caller holds the turn, and holds the links
/// after this.
pub(super) async fn hold_organizations_of_links_to(
    scope: &mut Scope<'_>,
    _turn: link_locks::Turn,
    addresses: &[String],
) -> Result<(), StoreError> {
    if addresses.is_empty() {
        return Ok(());
    }
    // The letters are folded by the database on both sides, as it folds them wherever
    // an address is compared.
    let mut sql = scope.sql("SELECT DISTINCT org_id FROM invitations WHERE ");
    for (index, address) in addresses.iter().enumerate() {
        let or = if index == 0 { "" } else { " OR " };
        sql.push(or)
            .push_bind("lower(recipient) = lower(", address.as_str())
            .push(")");
    }
    sql.push(" ORDER BY org_id");
    let organizations: Vec<String> = scope.all(sql).await?;
    for org_id in &organizations {
        link_locks::hold_organization(scope, org_id).await?;
    }
    Ok(())
}

/// Removes the links that were mailed to one of the addresses and that nobody used,
/// takes the address out of those that were used, and removes the sign-ins through a
/// provider that are held for somebody of the address to say that the account is
/// theirs. The caller holds the organizations of the links.
pub(super) async fn forget_addresses(
    scope: &mut Scope<'_>,
    addresses: &[String],
) -> Result<(), StoreError> {
    for address in addresses {
        let mut sql =
            scope.sql("DELETE FROM invitations WHERE uses = 0 AND lower(recipient) = lower(");
        sql.bind(address.as_str()).push(")").push(UNLIKE_ANY);
        scope.execute(sql).await?;
        let mut sql =
            scope.sql("UPDATE invitations SET recipient = NULL WHERE lower(recipient) = lower(");
        sql.bind(address.as_str()).push(")");
        scope.execute(sql).await?;
        let mut sql = scope.sql("DELETE FROM oidc_held_sign_ins WHERE lower(email) = lower(");
        sql.bind(address.as_str()).push(")");
        scope.execute(sql).await?;
    }
    Ok(())
}
