//! Post-restore integrity checks for PostgreSQL 18 security, extractable attachment
//! search text, and PIPA immutable ledgers: seeds real rows across all four PIPA
//! registers and a minimal `.docx` attachment before `backup.sh`, verifies that
//! `operator_audit_log` preserved every pre-backup entry and gained only the two
//! admin-socket entries recorded by `restore.sh` (`reindex_search`, `reconcile_files`),
//! verifies that the other three PIPA registers and `files.search_text` survived
//! identically, re-runs `checks::database_role` on the restored volume, verifies all four
//! PIPA immutability triggers block live `UPDATE`/`DELETE` as role `fvoci`, verifies
//! `_sqlx_migrations` stays read-only, `pg_stat_statements` stays confined to database
//! `postgres`, and all `public` trigger functions keep their pinned `search_path` and
//! owner-only `EXECUTE` privileges.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::json;

use super::super::checks::{as_the_server_role, database_role};
use super::super::scenario::Client;
use super::super::{Trial, hex, random};
use crate::steps::say;

/// The four PIPA immutable ledgers and their `BEFORE UPDATE OR DELETE` trigger names.
const PIPA_TRIGGERS: [(&str, &str); 4] = [
    ("operator_audit_log", "operator_audit_log_is_kept"),
    ("admin_privilege_log", "admin_privilege_log_is_kept"),
    ("privacy_destruction_log", "privacy_destruction_log_is_kept"),
    ("user_consent_log", "user_consent_log_is_kept"),
];

/// PIPA ledgers whose exact row sets must remain unchanged across backup and restore.
pub(super) const PIPA_EXACT_TABLES: [&str; 3] = [
    "admin_privilege_log",
    "privacy_destruction_log",
    "user_consent_log",
];

/// Expected actions appended to `operator_audit_log` by `restore.sh` via the admin socket.
const RESTORE_AUDIT_ACTIONS: [&str; 2] = ["reconcile_files", "reindex_search"];

/// Lower bound on `public` trigger functions in the baseline schema (currently 13); a
/// smaller count after restore indicates trigger functions were dropped or skipped.
const MIN_PUBLIC_FUNCTIONS: usize = 9;

/// Unique ASCII token embedded in the synthetic `.docx` uploaded before `backup.sh`.
pub(super) const ATTACHMENT_TOKEN: &str = "DOCX_RESTORE_W10E";

/// Unique Korean compound embedded in the synthetic `.docx` uploaded before `backup.sh`.
pub(super) const ATTACHMENT_KOREAN: &str = "보관규정";

/// Full text written into `word/document.xml` of the synthetic `.docx`.
pub(super) const ATTACHMENT_TEXT: &str = "첨부문서 보관규정 DOCX_RESTORE_W10E 확인";

/// Workspace search query splitting the Korean compound plus the ASCII token to verify
/// both `files.search_text` survival and `OpenSearch` nori reindexing after `restore.sh`.
pub(super) const ATTACHMENT_QUERY: &str = "보관 규정 DOCX_RESTORE_W10E";

/// Runs a superuser `psql` query against `dbname` and returns trimmed stdout.
fn psql_as_postgres(trial: &Trial, dbname: &str, sql: &str) -> Result<String> {
    let answer = trial.compose(&[
        "exec",
        "-T",
        "postgres",
        "psql",
        "--username=postgres",
        &format!("--dbname={dbname}"),
        "--no-psqlrc",
        "--no-align",
        "--tuples-only",
        "--set",
        "ON_ERROR_STOP=1",
        "--command",
        sql,
    ])?;
    ensure!(answer.succeeded, "psql ({dbname}) failed: {}", answer.error);
    Ok(answer.output)
}

/// Sends `POST <path>` over the server's local Unix admin socket inside container `fvoci`.
///
/// # Errors
///
/// Fails if `docker compose exec` fails or the server returns a non-200/204 status.
fn post_admin_socket(trial: &Trial, path: &str) -> Result<()> {
    let script = r#"
        my ($path) = @ARGV;
        my $s = IO::Socket::UNIX->new(Peer => $ENV{FVOCI_ADMIN_SOCKET_PATH} || "/var/tmp/fvoci_local.socket")
            or die "cannot open admin socket: $!\n";
        print $s "POST $path HTTP/1.0\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n";
        local $/;
        my $r = <$s> // "";
        print $r;
        exit($r =~ m{^HTTP/\S+ 20[04]\b} ? 0 : 1);
    "#;
    let answer = trial.compose(&[
        "exec",
        "-T",
        "fvoci",
        "perl",
        "-MIO::Socket::UNIX",
        "-e",
        script,
        "--",
        path,
    ])?;
    ensure!(
        answer.succeeded,
        "admin socket POST {path} failed: {} {}",
        answer.output,
        answer.error
    );
    Ok(())
}

/// Seeds real rows in all four PIPA immutable registers (`user_consent_log`,
/// `admin_privilege_log`, `privacy_destruction_log`, and `operator_audit_log`) through
/// the HTTP API and Unix admin socket before `backup.sh`.
///
/// # Errors
///
/// Fails if consent recording, disposable signup, admin promotion, or erasure fails.
pub(super) fn seed_pipa_registers(
    trial: &Trial,
    directory: &Path,
    keeper: &Client<'_>,
) -> Result<()> {
    // 1. Explicit consent record -> `user_consent_log`.
    keeper.expect(
        "POST",
        "/api/v1/users/me/consent",
        Some(&json!({
            "acceptedTerms": true,
            "acceptedPrivacy": true,
            "confirmedAge": true,
        })),
    )?;
    // 2. Grant instance admin via Unix socket -> `admin_privilege_log` + `operator_audit_log`.
    post_admin_socket(trial, "/api/v1/admin/users/keeper/admin")?;

    // 3. Register a disposable account in an isolated cookie jar and erase it via the
    //    Unix admin socket -> `privacy_destruction_log` + `operator_audit_log`.
    let ephemeral_dir = directory.join("ephemeral-signup");
    std::fs::create_dir_all(&ephemeral_dir)
        .with_context(|| format!("creating {}", ephemeral_dir.display()))?;
    let password = hex(&random::<16>()?);
    let signup = (|| -> Result<()> {
        let client = Client::new(&trial.base, &ephemeral_dir)?;
        client.expect(
            "POST",
            "/api/v1/register",
            Some(&json!({
                "username": "keptephemeral",
                "email": "keptephemeral@example.com",
                "password": password,
                "organizationName": "",
            })),
        )?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&ephemeral_dir);
    signup?;
    post_admin_socket(trial, "/api/v1/admin/users/keptephemeral/erase")
}

/// Builds a minimal valid uncompressed (STORE) `.docx` ZIP containing `word/document.xml`
/// with `text` inside a single paragraph.
#[must_use]
pub(super) fn build_minimal_docx(text: &str) -> Vec<u8> {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{escaped}</w:t></w:r></w:p></w:body></w:document>"#
    );
    build_stored_zip("word/document.xml", xml.as_bytes())
}

/// Builds a single-entry uncompressed (STORE, method 0) ZIP archive with IEEE CRC-32.
fn build_stored_zip(entry_name: &str, payload: &[u8]) -> Vec<u8> {
    let name = entry_name.as_bytes();
    let name_len = u16::try_from(name.len()).expect("synthetic zip entry name fits u16");
    let data_len = u32::try_from(payload.len()).expect("synthetic zip payload fits u32");
    let checksum = crc32_ieee(payload);

    let mut out = Vec::with_capacity(98 + name.len() * 2 + payload.len());
    // Local file header (30 bytes + name + payload)
    out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
    out.extend_from_slice(&20_u16.to_le_bytes()); // version needed: 2.0
    out.extend_from_slice(&0_u16.to_le_bytes()); // general purpose flags
    out.extend_from_slice(&0_u16.to_le_bytes()); // compression method: STORE
    out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0_u16.to_le_bytes()); // mod date
    out.extend_from_slice(&checksum.to_le_bytes());
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // extra field length
    out.extend_from_slice(name);
    out.extend_from_slice(payload);

    let cd_offset = u32::try_from(out.len()).expect("central directory offset fits u32");
    // Central directory header (46 bytes + name)
    out.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
    out.extend_from_slice(&20_u16.to_le_bytes()); // version made by
    out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
    out.extend_from_slice(&0_u16.to_le_bytes()); // flags
    out.extend_from_slice(&0_u16.to_le_bytes()); // method: STORE
    out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0_u16.to_le_bytes()); // mod date
    out.extend_from_slice(&checksum.to_le_bytes());
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
    out.extend_from_slice(&0_u16.to_le_bytes()); // comment len
    out.extend_from_slice(&0_u16.to_le_bytes()); // disk number start
    out.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
    out.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
    out.extend_from_slice(&0_u32.to_le_bytes()); // local header offset
    out.extend_from_slice(name);

    let cd_size = u32::try_from(out.len())
        .expect("central directory end fits u32")
        .saturating_sub(cd_offset);
    // End of central directory record (22 bytes)
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0_u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&1_u16.to_le_bytes()); // entries on disk
    out.extend_from_slice(&1_u16.to_le_bytes()); // total entries
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // comment len
    out
}

/// Computes the IEEE 802.3 CRC-32 checksum used by ZIP headers.
fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Reads `files.search_text` for `(container_id, file_id)` from PostgreSQL.
///
/// # Errors
///
/// Fails if `container_id` or `file_id` contains unexpected characters or if `psql` fails.
pub(super) fn file_search_text(trial: &Trial, container_id: &str, file_id: &str) -> Result<String> {
    ensure!(
        !container_id.is_empty()
            && container_id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b'-'),
        "unexpected container_id: {container_id}"
    );
    ensure!(
        !file_id.is_empty()
            && file_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_')),
        "unexpected file_id: {file_id}"
    );
    let sql = format!(
        "SELECT search_text FROM files WHERE container_id = '{container_id}'::uuid AND name = '{file_id}'"
    );
    psql_as_postgres(trial, "fvoci", &sql)
}

/// Snapshots sorted row IDs of the exact-parity PIPA registers (`admin_privilege_log`,
/// `privacy_destruction_log`, and `user_consent_log`), requiring at least one row in each.
///
/// # Errors
///
/// Fails if any query fails or if any register holds zero rows.
pub(super) fn pipa_register_snapshots(
    trial: &Trial,
) -> Result<BTreeMap<&'static str, Vec<String>>> {
    let mut snapshots = BTreeMap::new();
    for table in PIPA_EXACT_TABLES {
        let out = psql_as_postgres(
            trial,
            "fvoci",
            &format!("SELECT id::text FROM {table} ORDER BY id"),
        )?;
        let ids: Vec<String> = out
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        ensure!(!ids.is_empty(), "PIPA register {table} has no rows");
        snapshots.insert(table, ids);
    }
    Ok(snapshots)
}

/// Verifies that every pre-backup row in `admin_privilege_log`, `privacy_destruction_log`,
/// and `user_consent_log` survived `restore.sh` identically.
///
/// # Errors
///
/// Fails if any register's restored ID list differs from its pre-backup snapshot.
pub(super) fn verify_pipa_registers_after_restore(
    before: &BTreeMap<&'static str, Vec<String>>,
    after: &BTreeMap<&'static str, Vec<String>>,
) -> Result<()> {
    for table in PIPA_EXACT_TABLES {
        let expected = before.get(table);
        let actual = after.get(table);
        ensure!(
            expected.is_some() && expected == actual,
            "PIPA register {table} changed across restore:\nbefore {expected:?}\nafter  {actual:?}"
        );
    }
    Ok(())
}

/// Reads `(id, action)` rows from `operator_audit_log`, ordered by `id`.
///
/// # Errors
///
/// Fails if `psql` fails or any returned line is malformed or has an empty field.
pub(super) fn operator_audit_rows(trial: &Trial) -> Result<Vec<(String, String)>> {
    let out = psql_as_postgres(
        trial,
        "fvoci",
        "SELECT id::text || '|' || action FROM operator_audit_log ORDER BY id",
    )?;
    parse_audit_rows(&out)
}

/// Parses `id|action` lines returned by [`operator_audit_rows`].
fn parse_audit_rows(output: &str) -> Result<Vec<(String, String)>> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let Some((id, action)) = line.split_once('|') else {
                bail!("unexpected operator_audit_log row: {line}");
            };
            let id = id.trim();
            let action = action.trim();
            ensure!(
                !id.is_empty() && !action.is_empty(),
                "blank field in operator_audit_log row: {line}"
            );
            Ok((id.to_owned(), action.to_owned()))
        })
        .collect()
}

/// Verifies that every pre-backup `operator_audit_log` entry survived intact and that the
/// only rows appended during `restore.sh` are `reconcile_files` and `reindex_search`.
///
/// # Errors
///
/// Fails if the post-restore row count does not equal `before.len() + 2`, if any
/// pre-backup entry is missing or altered, or if the newly added actions differ from
/// `["reconcile_files", "reindex_search"]`.
pub(super) fn verify_operator_audit_after_restore(
    before: &[(String, String)],
    after: &[(String, String)],
) -> Result<()> {
    ensure!(
        after.len() == before.len() + RESTORE_AUDIT_ACTIONS.len(),
        "operator_audit_log had {} rows before restore and {} after (expected {})",
        before.len(),
        after.len(),
        before.len() + RESTORE_AUDIT_ACTIONS.len()
    );
    let after_map: BTreeMap<&str, &str> = after
        .iter()
        .map(|(id, action)| (id.as_str(), action.as_str()))
        .collect();
    let mut before_ids = BTreeMap::new();
    for (id, action) in before {
        let Some(restored_action) = after_map.get(id.as_str()) else {
            bail!("operator_audit_log entry {id} ({action}) is missing after restore");
        };
        ensure!(
            *restored_action == action.as_str(),
            "operator_audit_log entry {id} changed action from {action} to {restored_action}"
        );
        before_ids.insert(id.as_str(), action.as_str());
    }
    let mut added: Vec<&str> = after
        .iter()
        .filter(|(id, _)| !before_ids.contains_key(id.as_str()))
        .map(|(_, action)| action.as_str())
        .collect();
    added.sort_unstable();
    ensure!(
        added == RESTORE_AUDIT_ACTIONS,
        "operator_audit_log gained {added:?} after restore, expected {RESTORE_AUDIT_ACTIONS:?}"
    );
    Ok(())
}

/// Re-verifies the `fvoci` role and forced `org_wall` RLS, PIPA immutability triggers on
/// all four ledgers, `_sqlx_migrations` read-only lock, `pg_stat_statements` isolation,
/// and `public` trigger function privileges on the restored volume.
///
/// # Errors
///
/// Fails if any post-restore database role, RLS, trigger, privilege, extension, or
/// function check fails.
pub(super) fn verify_post_restore_security(trial: &Trial) -> Result<()> {
    database_role(trial)?;
    verify_pipa_triggers(trial)?;
    verify_migrations_lock(trial)?;
    verify_pg_stat_statements_and_functions(trial)?;
    say(
        "    fvoci role/RLS, all 4 PIPA triggers, _sqlx_migrations lock, pg_stat_statements and function ACLs survived restore",
    );
    Ok(())
}

fn verify_pipa_triggers(trial: &Trial) -> Result<()> {
    for (table, trigger) in PIPA_TRIGGERS {
        let query = format!(
            "SELECT count(*) FROM pg_trigger t \
             JOIN pg_class c ON c.oid = t.tgrelid \
             JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = 'public' AND c.relname = '{table}' \
               AND t.tgname = '{trigger}' AND t.tgenabled = 'O' AND NOT t.tgisinternal"
        );
        let enabled = psql_as_postgres(trial, "fvoci", &query)?;
        ensure!(
            enabled == "1",
            "PIPA immutability trigger {trigger} on {table} is not enabled after restore ({enabled})"
        );
    }
    for (label, statement) in [
        (
            "UPDATE operator_audit_log",
            "UPDATE operator_audit_log SET reason = 'tampered'",
        ),
        (
            "DELETE operator_audit_log",
            "DELETE FROM operator_audit_log",
        ),
        (
            "UPDATE admin_privilege_log",
            "UPDATE admin_privilege_log SET reason = 'tampered'",
        ),
        (
            "DELETE admin_privilege_log",
            "DELETE FROM admin_privilege_log",
        ),
        (
            "UPDATE privacy_destruction_log",
            "UPDATE privacy_destruction_log SET reason = 'tampered'",
        ),
        (
            "DELETE privacy_destruction_log",
            "DELETE FROM privacy_destruction_log",
        ),
        (
            "UPDATE user_consent_log",
            "UPDATE user_consent_log SET source = 'reconsent'",
        ),
        ("DELETE user_consent_log", "DELETE FROM user_consent_log"),
    ] {
        let attempt = as_the_server_role(trial, statement)?;
        ensure!(
            !attempt.succeeded && attempt.error.contains("is not changed or removed"),
            "{label} as role fvoci was not blocked after restore: {} {}",
            attempt.output,
            attempt.error
        );
    }
    Ok(())
}

fn verify_migrations_lock(trial: &Trial) -> Result<()> {
    let privs = psql_as_postgres(
        trial,
        "fvoci",
        "SELECT has_table_privilege('fvoci', 'public._sqlx_migrations', 'SELECT') || '|' || \
         has_table_privilege('fvoci', 'public._sqlx_migrations', 'INSERT') || '|' || \
         has_table_privilege('fvoci', 'public._sqlx_migrations', 'UPDATE') || '|' || \
         has_table_privilege('fvoci', 'public._sqlx_migrations', 'DELETE') || '|' || \
         has_table_privilege('fvoci', 'public._sqlx_migrations', 'TRUNCATE')",
    )?;
    ensure!(
        privs == "true|false|false|false|false",
        "role fvoci has unexpected _sqlx_migrations privileges after restore: {privs}"
    );
    let delete_attempt = as_the_server_role(trial, "DELETE FROM _sqlx_migrations")?;
    ensure!(
        !delete_attempt.succeeded && delete_attempt.error.contains("permission denied"),
        "role fvoci was allowed to delete from _sqlx_migrations after restore: {} {}",
        delete_attempt.output,
        delete_attempt.error
    );
    Ok(())
}

fn verify_pg_stat_statements_and_functions(trial: &Trial) -> Result<()> {
    let in_postgres = psql_as_postgres(
        trial,
        "postgres",
        "SELECT count(*) FROM pg_extension WHERE extname = 'pg_stat_statements'",
    )?;
    ensure!(
        in_postgres == "1",
        "pg_stat_statements extension missing in database postgres after restore"
    );
    let in_fvoci = psql_as_postgres(
        trial,
        "fvoci",
        "SELECT count(*) FROM pg_extension WHERE extname = 'pg_stat_statements'",
    )?;
    ensure!(
        in_fvoci == "0",
        "pg_stat_statements unexpectedly installed in database fvoci after restore"
    );
    let func_count: usize = psql_as_postgres(
        trial,
        "fvoci",
        "SELECT count(*) FROM pg_proc WHERE pronamespace = 'public'::regnamespace",
    )?
    .parse()
    .context("parsing public trigger function count")?;
    ensure!(
        func_count >= MIN_PUBLIC_FUNCTIONS,
        "expected at least {MIN_PUBLIC_FUNCTIONS} public trigger functions after restore, found {func_count}"
    );
    let bad_funcs = psql_as_postgres(
        trial,
        "fvoci",
        "SELECT p.proname FROM pg_proc AS p \
         WHERE p.pronamespace = 'public'::regnamespace \
           AND (p.prosecdef \
                OR NOT ('search_path=public, pg_temp' = ANY(COALESCE(p.proconfig, ARRAY[]::text[]))) \
                OR EXISTS (SELECT 1 FROM aclexplode(COALESCE(p.proacl, acldefault('f', p.proowner))) AS a \
                           WHERE a.grantee <> p.proowner AND a.privilege_type = 'EXECUTE'))",
    )?;
    ensure!(
        bad_funcs.is_empty(),
        "public trigger functions lost search_path or EXECUTE isolation after restore: {bad_funcs}"
    );
    Ok(())
}

/// Whether `param` inside `${...}` contains an unescaped single quote (which breaks
/// `shellcheck` SC1011 inside double-quoted parameter-expansion messages).
#[cfg(test)]
fn has_unescaped_apostrophe(param: &str) -> bool {
    let mut escaped = false;
    for ch in param.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
        } else if ch == '\'' {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use super::*;

    #[test]
    fn parse_audit_rows_reads_id_action_pairs() {
        let rows = parse_audit_rows("id-1|update_policies\nid-2|reindex_search\n")
            .expect("valid id|action lines");
        assert_eq!(
            rows,
            vec![
                ("id-1".to_owned(), "update_policies".to_owned()),
                ("id-2".to_owned(), "reindex_search".to_owned()),
            ]
        );
        assert_eq!(
            parse_audit_rows("").expect("empty"),
            Vec::<(String, String)>::new()
        );
        for bad in ["malformed-line", "|action", "id|", "|", "  |  "] {
            assert!(
                parse_audit_rows(bad).is_err(),
                "expected error for malformed row {bad:?}"
            );
        }
    }

    #[test]
    fn restore_audit_delta_accepts_preserved_rows_plus_reindex_and_reconcile() {
        let before = vec![("id-1".to_owned(), "update_policies".to_owned())];
        let after = vec![
            ("id-1".to_owned(), "update_policies".to_owned()),
            ("id-2".to_owned(), "reindex_search".to_owned()),
            ("id-3".to_owned(), "reconcile_files".to_owned()),
        ];
        verify_operator_audit_after_restore(&before, &after)
            .expect("pre-backup rows plus reindex_search and reconcile_files pass");
    }

    #[test]
    fn restore_audit_delta_rejects_missing_modified_or_unexpected_rows() {
        let before = vec![("id-1".to_owned(), "update_policies".to_owned())];
        // Missing pre-backup row
        let missing = vec![
            ("id-2".to_owned(), "reindex_search".to_owned()),
            ("id-3".to_owned(), "reconcile_files".to_owned()),
        ];
        assert!(verify_operator_audit_after_restore(&before, &missing).is_err());

        // Modified action on pre-backup row
        let altered = vec![
            ("id-1".to_owned(), "erase_user".to_owned()),
            ("id-2".to_owned(), "reindex_search".to_owned()),
            ("id-3".to_owned(), "reconcile_files".to_owned()),
        ];
        assert!(verify_operator_audit_after_restore(&before, &altered).is_err());

        // Only one restore action present
        let partial = vec![
            ("id-1".to_owned(), "update_policies".to_owned()),
            ("id-2".to_owned(), "reindex_search".to_owned()),
        ];
        assert!(verify_operator_audit_after_restore(&before, &partial).is_err());

        // Duplicate pre-backup ID with extra rows violates exact post-restore count
        let duplicated = vec![
            ("id-1".to_owned(), "update_policies".to_owned()),
            ("id-1".to_owned(), "update_policies".to_owned()),
            ("id-2".to_owned(), "reindex_search".to_owned()),
            ("id-3".to_owned(), "reconcile_files".to_owned()),
        ];
        assert!(verify_operator_audit_after_restore(&before, &duplicated).is_err());
    }

    #[test]
    fn minimal_docx_is_a_valid_stored_zip_containing_document_xml() {
        let bytes = build_minimal_docx(ATTACHMENT_TEXT);
        assert_eq!(&bytes[..4], b"PK\x03\x04", "local file header magic");
        let name = b"word/document.xml";
        let name_len = usize::from(u16::from_le_bytes([bytes[26], bytes[27]]));
        let data_len = usize::try_from(u32::from_le_bytes([
            bytes[18], bytes[19], bytes[20], bytes[21],
        ]))
        .expect("u32 fits usize");
        assert_eq!(&bytes[30..30 + name_len], name);
        let payload = &bytes[30 + name_len..30 + name_len + data_len];
        let stored_crc = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]);
        assert_eq!(stored_crc, crc32_ieee(payload));
        let xml = std::str::from_utf8(payload).expect("valid UTF-8 XML");
        assert!(xml.contains(ATTACHMENT_KOREAN));
        assert!(xml.contains(ATTACHMENT_TOKEN));
        assert_eq!(&bytes[bytes.len() - 22..bytes.len() - 18], b"PK\x05\x06");
    }

    #[test]
    fn docker_shell_scripts_parse_cleanly_under_posix_sh_and_have_no_unquoted_apostrophe_in_param()
    {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let scripts = [
            "docker/backup.sh",
            "docker/ops.sh",
            "docker/restore.sh",
            "docker/update.sh",
            "docker/offsite.sh",
            "docker/postgres/fvoci-role.sh",
        ];
        for rel in scripts {
            let path = root.join(rel);
            let output = Command::new("sh")
                .arg("-n")
                .arg(&path)
                .output()
                .expect("running sh -n");
            assert!(
                output.status.success(),
                "{rel} failed sh -n: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let contents = std::fs::read_to_string(&path).expect("reading docker shell script");
            for (line_no, line) in contents.lines().enumerate() {
                let trimmed = line.trim_start();
                if trimmed.starts_with('#') {
                    continue;
                }
                for rest in trimmed.split("${").skip(1) {
                    if let Some((param, _)) = rest.split_once('}') {
                        assert!(
                            !has_unescaped_apostrophe(param),
                            "{rel}:{} has an unescaped apostrophe inside ${{{param}}} (breaks shellcheck SC1011)",
                            line_no + 1
                        );
                    }
                }
            }
        }
        assert!(has_unescaped_apostrophe("VAR:?the user's password"));
        assert!(!has_unescaped_apostrophe(r#"name#[\"\']"#));
    }
}
