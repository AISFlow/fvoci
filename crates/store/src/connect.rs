//! Turning the server's `database_connection` setting into connection options, and the
//! versions of PostgreSQL the store runs on.
//!
//! `database_connection` is a `postgres://` URL. Parameters this server does not
//! understand are an error rather than silently dropped, so a setting that has no
//! effect is noticed at startup.

use std::str::FromStr;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgSslMode};

use crate::error::StoreError;

/// The oldest PostgreSQL the store runs on, as `server_version_num` gives it: 17.0. The
/// schema is written for 18 and runs unchanged on 17, 18 and 19, which the tests cover;
/// a later major is not refused.
pub(crate) const OLDEST_SERVER_VERSION_NUM: i64 = 170_000;

/// Refuses a PostgreSQL older than [`OLDEST_SERVER_VERSION_NUM`], whose `server_version`
/// is `version` and `server_version_num` is `version_num`.
///
/// # Errors
///
/// Returns [`StoreError::Config`], which names the versions the store runs on.
pub(crate) fn refuse_old_server(version_num: i64, version: &str) -> Result<(), StoreError> {
    if version_num >= OLDEST_SERVER_VERSION_NUM {
        return Ok(());
    }
    Err(StoreError::Config(format!(
        "the database server runs PostgreSQL {version} (server_version_num {version_num}); \
         fvoci runs on PostgreSQL 17 or later: 17, 18 (the version it is built for) and 19"
    )))
}

/// How many prepared statements a connection keeps, the least recently used given up
/// first: more than sqlx's 100, which the store's few hundred distinct statements of a
/// mixed load (each list of binds its own) push out of the cache, to be parsed and
/// planned again the next time they run. A kept statement holds its parse tree and plan
/// in the connection's server process, some kilobytes, so the 20 connections of the
/// pool keep ten thousand at most.
pub(crate) const STATEMENT_CACHE_CAPACITY: usize = 512;

/// Connection settings for PostgreSQL derived from a `database_connection`.
#[derive(Clone)]
pub(crate) struct PostgresSettings {
    pub(crate) options: PgConnectOptions,
    /// How long to wait for a connection, from `connect_timeout`.
    pub(crate) connect_timeout: Option<Duration>,
}

/// What takes the place of a password in [`PostgresSettings`]' `Debug`.
const REDACTED: &str = "<redacted>";

impl std::fmt::Debug for PostgresSettings {
    /// The options as sqlx shows them, with a password given in the URL (or by
    /// `PGPASSWORD`) shown as [`REDACTED`], so that no log or panic message holds it.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PostgresSettings")
            .field("options", &self.options.clone().password(REDACTED))
            .field("connect_timeout", &self.connect_timeout)
            .finish()
    }
}

/// Parses a PostgreSQL `database_connection`: a `postgres://` (or `postgresql://`) URL.
///
/// Recognized parameters are `sslmode`, `sslrootcert`, `sslcert`, `sslkey`,
/// `application_name`, `search_path` and `connect_timeout` (seconds).
pub(crate) fn postgres_settings(connection: &str) -> Result<PostgresSettings, StoreError> {
    if !(connection.starts_with("postgres://") || connection.starts_with("postgresql://")) {
        return Err(StoreError::Config(
            "database_connection is no postgres:// URL".to_owned(),
        ));
    }
    let (base, query) = connection.split_once('?').unwrap_or((connection, ""));
    let mut options = PgConnectOptions::from_str(base)
        .map_err(|error| {
            StoreError::Config(format!("database_connection is not a valid URL: {error}"))
        })?
        .statement_cache_capacity(STATEMENT_CACHE_CAPACITY);

    let mut connect_timeout = None;
    for (key, value) in query_pairs(query) {
        options = match key {
            "sslmode" => options
                .ssl_mode(PgSslMode::from_str(value).map_err(|_| unsupported_value(key, value))?),
            "sslrootcert" => options.ssl_root_cert(value),
            "sslcert" => options.ssl_client_cert(value),
            "sslkey" => options.ssl_client_key(value),
            "application_name" => options.application_name(value),
            "search_path" => options.options([("search_path", value)]),
            "connect_timeout" => {
                let seconds: u64 = value.parse().map_err(|_| not_a_number(key, value))?;
                connect_timeout = Some(Duration::from_secs(seconds));
                options
            }
            _ => return Err(unsupported_parameter(key)),
        };
    }
    Ok(PostgresSettings {
        options,
        connect_timeout,
    })
}

/// Splits a URL query string into its `key=value` pairs. A key without `=` has an empty
/// value.
fn query_pairs(query: &str) -> impl Iterator<Item = (&str, &str)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
}

fn unsupported_parameter(key: &str) -> StoreError {
    StoreError::Config(format!(
        "database_connection parameter {key:?} is not supported"
    ))
}

fn unsupported_value(key: &str, value: &str) -> StoreError {
    StoreError::Config(format!(
        "database_connection parameter {key}={value:?} is not supported"
    ))
}

fn not_a_number(key: &str, value: &str) -> StoreError {
    StoreError::Config(format!(
        "database_connection parameter {key}={value:?} is not a number"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_error<T: std::fmt::Debug>(result: Result<T, StoreError>) -> String {
        match result {
            Err(StoreError::Config(message)) => message,
            other => panic!("expected a configuration error, got {other:?}"),
        }
    }

    #[test]
    fn a_server_older_than_17_is_refused_and_17_to_19_and_later_are_not() {
        for (version_num, version) in [(160_004, "16.4"), (150_000, "15.0"), (0, "")] {
            let message = config_error(refuse_old_server(version_num, version));
            assert!(
                message.contains(&format!("PostgreSQL {version} ")),
                "{message}"
            );
            assert!(message.contains("17 or later"), "{message}");
        }
        for version_num in [170_000, 170_005, 180_001, 190_000, 200_000] {
            refuse_old_server(version_num, "x").expect("a supported or later major");
        }
    }

    #[test]
    fn postgres_connections() {
        let url = postgres_settings(
            "postgres://fvoci:secret@db.example/fvoci?sslmode=disable&connect_timeout=10",
        )
        .expect("the documented URL form");
        assert_eq!(url.options.get_host(), "db.example");
        assert_eq!(url.options.get_username(), "fvoci");
        assert_eq!(url.options.get_database(), Some("fvoci"));
        assert_eq!(url.connect_timeout, Some(Duration::from_secs(10)));

        postgres_settings("postgresql://u@h/db?search_path=s&application_name=a")
            .expect("search_path and application_name are supported");
    }

    /// sqlx has no getter for it; its options say it in their `Debug`, which the
    /// settings' own `Debug` shows without the password.
    #[test]
    fn a_connection_keeps_more_statements_than_sqlx_by_default() {
        let settings = postgres_settings("postgres://fvoci:hunter2-secret@h/db").expect("a URL");
        let shown = format!("{settings:?}");
        assert!(
            shown.contains(&format!(
                "statement_cache_capacity: {STATEMENT_CACHE_CAPACITY}"
            )),
            "{shown}"
        );
        assert!(
            !shown.contains("hunter2"),
            "the password is not shown: {shown}"
        );
        assert!(shown.contains(REDACTED), "{shown}");
    }

    #[test]
    fn postgres_connections_refuse_what_they_do_not_understand() {
        assert!(
            config_error(postgres_settings("postgres://u@h/db?fallback=1"))
                .contains("\"fallback\"")
        );
        assert!(
            config_error(postgres_settings("postgres://u@h/db?sslmode=maybe")).contains("sslmode")
        );
        assert!(
            config_error(postgres_settings("dbname=fvoci sslmode=disable"))
                .contains("no postgres:// URL")
        );
        assert!(
            config_error(postgres_settings("postgres://u@h/db?binary_parameters=yes"))
                .contains("\"binary_parameters\"")
        );
        assert!(
            config_error(postgres_settings("postgres://u@h/db?host=other")).contains("\"host\"")
        );
        assert!(
            config_error(postgres_settings("postgres://u@h/db?connect_timeout=x"))
                .contains("not a number")
        );
    }
}
