//! The lock that makes one process the server of a database: what runs in the
//! background and what the start cleans up run in that process only.
//!
//! It is an advisory lock of a session, on a connection of its own outside the pool,
//! keyed by the schema the tables are in: it lasts as long as that connection does, and
//! nothing the transactions of the pool set touches it. It needs a session of its own on
//! the database server: a pooler that hands a server's session to several clients (the
//! transaction mode of `PgBouncer`) shares the lock out.

use sqlx::Connection as _;
use sqlx::postgres::PgConnection;

use crate::Store;
use crate::error::StoreError;

/// The first key of the advisory lock, the same for every server: `fvoc`. The second
/// is the hash of the schema the tables are in ([`SCHEMA_KEY`]), so that servers of
/// other schemas of one database do not hold each other back.
const LOCK_CLASS: i32 = i32::from_be_bytes(*b"fvoc");

/// The second key of the lock, as the database works it out.
const SCHEMA_KEY: &str = "hashtext(COALESCE(current_schema(), ''))";

/// The condition on `pg_locks` (as `l`) that is a lock of a server of this database
/// whose second key is `key`, an expression.
fn the_lock(key: &str) -> String {
    format!(
        "l.locktype = 'advisory' AND l.granted \
         AND l.database = (SELECT oid FROM pg_database WHERE datname = current_database()) \
         AND l.classid = {LOCK_CLASS}::oid AND l.objid = ({key})::int4::oid AND l.objsubid = 2"
    )
}

/// How the database server keeps the connection that holds the lock: it asks the
/// client every few seconds once the connection is quiet, so that the lock of a server
/// whose host went away is let go in about half a minute, not in the hours of the
/// system's defaults. Set once connected, not in the startup packet, which some
/// poolers refuse to carry settings in.
const KEEPALIVES: &str = "SET tcp_keepalives_idle = 10; SET tcp_keepalives_interval = 5; \
     SET tcp_keepalives_count = 3";

/// The lock of the server of a database, held until it is released or dropped (see the
/// module).
#[derive(Debug)]
pub struct ServerLock {
    /// The connection whose session holds the advisory lock.
    conn: tokio::sync::Mutex<PgConnection>,
    /// The lock's second key.
    key: i32,
}

impl Store {
    /// Takes the lock of the server of the database if no other process holds it, and
    /// leaves `holder` with it: a few words that whoever is refused the lock is told
    /// ([`Store::server_lock_holder`]). Returns `None` if another holds it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the database cannot be reached.
    pub async fn try_lock_server(&self, holder: &str) -> Result<Option<ServerLock>, StoreError> {
        let options = (*self.inner.pool.connect_options())
            .clone()
            .application_name(holder);
        let mut conn = PgConnection::connect_with(&options).await?;
        sqlx::raw_sql(KEEPALIVES).execute(&mut conn).await?;
        // The key of the schema now, which stays the lock's.
        let key: i32 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT {SCHEMA_KEY}")))
            .fetch_one(&mut conn)
            .await?;
        let taken: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1, $2)")
            .bind(LOCK_CLASS)
            .bind(key)
            .fetch_one(&mut conn)
            .await?;
        if !taken {
            conn.close().await?;
            return Ok(None);
        }
        Ok(Some(ServerLock {
            conn: tokio::sync::Mutex::new(conn),
            key,
        }))
    }

    /// Who holds the lock of the server of the database, in the words it was taken
    /// with, if anyone does, and the backend of its session, which
    /// `pg_terminate_backend` takes.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn server_lock_holder(&self) -> Result<Option<String>, StoreError> {
        self.with_conn(async |scope| {
            // Of a session of another role, only the backend may be shown.
            let mut sql = scope.sql(
                "SELECT concat_ws(', ', NULLIF(a.application_name, ''), \
                 'backend ' || l.pid, 'connected since ' || a.backend_start::text) \
                 FROM pg_locks l LEFT JOIN pg_stat_activity a ON a.pid = l.pid \
                 WHERE l.locktype = 'advisory' AND l.granted \
                 AND l.database = (SELECT oid FROM pg_database WHERE datname = current_database()) \
                 AND l.classid = (",
            );
            sql.bind(i64::from(LOCK_CLASS)).push([
                ")::oid AND l.objid = (",
                SCHEMA_KEY,
                ")::int4::oid AND l.objsubid = 2",
            ]);
            scope.first(sql).await
        })
        .await
    }
}

impl ServerLock {
    /// Whether the lock is still held: the connection answers and its session holds the
    /// lock.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the connection does not answer, after which
    /// the lock is to be taken for lost.
    pub async fn is_held(&self) -> Result<bool, StoreError> {
        let mut conn = self.conn.lock().await;
        let held: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM pg_locks l \
             WHERE l.pid = pg_backend_pid() AND {})",
            the_lock("$1")
        )))
        .bind(self.key)
        .fetch_one(&mut *conn)
        .await?;
        Ok(held)
    }

    /// Lets the lock go, for the next server. The session ends with its connection,
    /// and its lock with it.
    pub async fn release(self) {
        if let Err(error) = self.conn.into_inner().close().await {
            tracing::warn!(%error, "the connection of the server's lock did not close cleanly");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_class_is_fvoc() {
        assert_eq!(LOCK_CLASS, 1_719_037_795);
        assert!(the_lock("$1").contains("1719037795::oid"));
    }
}
