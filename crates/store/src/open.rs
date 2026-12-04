//! Opening and migrating a [`Store`] pool.

use sqlx::postgres::PgPoolOptions;

use super::{
    Arc, DEFAULT_MAX_CONNECTIONS, Duration, Inner, SchemaCheck, Store, StoreError, Tenant,
    body_versions, clock, comment_versions, connect, db, file_versions, schema, visibility,
};

impl Store {
    /// Brings the database's schema to this server's, when the connected role may
    /// change it: applies the migrations the database does not have yet; nothing for a
    /// schema that is this server's.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::SchemaNotOwned`] if the schema is to be changed and the
    /// role may not change it (it does not own the tables), [`StoreError::Schema`] if
    /// the database is not this server's to open or the role may not read and write
    /// its tables, and [`StoreError::Database`] if a statement fails.
    pub async fn migrate(&self) -> Result<(), StoreError> {
        match self.schema_change(&schema::STEPS).await? {
            SchemaCheck::Current => Ok(()),
            SchemaCheck::Behind => schema::migrate(self, &schema::STEPS).await,
        }
    }

    /// What [`Store::migrate`] would do to the database's schema, changing nothing.
    ///
    /// # Errors
    ///
    /// As [`Store::migrate`], for what it would refuse.
    pub async fn check_schema(&self) -> Result<SchemaCheck, StoreError> {
        self.with_conn(schema::refuse_unrecorded_schemas).await?;
        self.schema_change(&schema::STEPS).await
    }

    /// The change the schema is to have, if the role may make it.
    async fn schema_change(&self, steps: &[schema::Step]) -> Result<SchemaCheck, StoreError> {
        let state = schema::state(self, steps).await?;
        let may_change = schema::may_change(self).await?;
        let (change, reason) = match state {
            schema::SchemaState::Current => {
                if !may_change {
                    let ungranted = schema::ungranted_tables(self).await?;
                    if !ungranted.is_empty() {
                        let (role, schema) = schema::whereabouts(self).await?;
                        return Err(StoreError::Schema(format!(
                            "the role {role} may not read and write the tables {} of the \
                             schema {schema}: grant it SELECT, INSERT, UPDATE and DELETE on \
                             them (SELECT on _sqlx_migrations)",
                            ungranted.join(", ")
                        )));
                    }
                }
                return Ok(SchemaCheck::Current);
            }
            schema::SchemaState::Behind => (
                SchemaCheck::Behind,
                "migrations of this server are not applied yet".to_owned(),
            ),
            schema::SchemaState::Foreign(reason) if may_change => {
                return Err(StoreError::Schema(reason));
            }
            schema::SchemaState::Foreign(reason) => (SchemaCheck::Current, reason),
        };
        if may_change && change != SchemaCheck::Current {
            return Ok(change);
        }
        let (role, schema) = schema::whereabouts(self).await?;
        Err(StoreError::SchemaNotOwned {
            role,
            schema,
            reason,
        })
    }

    /// Connects to the database and leaves its schema as it is. Nothing but
    /// [`Store::role_past_the_wall`] works on such a store before [`Store::migrate`].
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Config`] if `database_connection` cannot be used or the
    /// database server runs a PostgreSQL older than 17, and [`StoreError::Database`] if
    /// the database cannot be reached.
    pub async fn open(connection: &str) -> Result<Self, StoreError> {
        Self::open_with_max_connections(connection, DEFAULT_MAX_CONNECTIONS).await
    }

    /// Connects to the database with an explicit pool size limit (`max_connections`) and
    /// leaves its schema as it is.
    ///
    /// # Errors
    ///
    /// As [`Store::open`].
    pub async fn open_with_max_connections(
        connection: &str,
        max_connections: u32,
    ) -> Result<Self, StoreError> {
        let settings = connect::postgres_settings(connection)?;
        let mut options = PgPoolOptions::new().max_connections(max_connections.max(1));
        if let Some(timeout) = settings.connect_timeout {
            options = options.acquire_timeout(timeout.max(Duration::from_secs(1)));
        }
        let pool = options.connect_with(settings.options).await?;
        let (version_num, version): (i64, String) = sqlx::query_as(
            "SELECT current_setting('server_version_num')::bigint, \
             current_setting('server_version')",
        )
        .fetch_one(&pool)
        .await?;
        if let Err(error) = connect::refuse_old_server(version_num, &version) {
            pool.close().await;
            return Err(error);
        }

        Ok(Self {
            tenant: Tenant::Unset,
            noting: db::Noting::Named,
            agent: None,
            inner: Arc::new(Inner {
                pool,
                comment_versions_kept: std::sync::atomic::AtomicUsize::new(
                    usize::try_from(comment_versions::DEFAULT_COMMENT_VERSIONS_KEPT)
                        .unwrap_or(usize::MAX),
                ),
                search_outbox: std::sync::atomic::AtomicBool::new(false),
                body_versions_kept: std::sync::atomic::AtomicU32::new(
                    body_versions::DEFAULT_BODY_VERSIONS_KEPT,
                ),
                body_versions_max_bytes: std::sync::atomic::AtomicU64::new(
                    body_versions::DEFAULT_BODY_VERSIONS_MAX_BYTES,
                ),
                file_versions_kept: std::sync::atomic::AtomicU32::new(
                    file_versions::DEFAULT_FILE_VERSIONS_KEPT,
                ),
                observer: std::sync::OnceLock::new(),
                visibility: visibility::Visibility::settling_for(visibility::SETTLE),
                revisions: crate::revisions::Revisions::settling_for(visibility::SETTLE),
                other_spellings: tokio::sync::OnceCell::new(),
                clock: clock::Clock::new(),
            }),
        })
    }
}
