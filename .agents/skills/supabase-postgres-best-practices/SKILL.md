---
name: supabase-postgres-best-practices
description: "Postgres best practices maintained by Supabase, for Postgres running anywhere. Load this skill BEFORE writing or changing anything that lives in a Postgres database: creating or altering tables and columns (including choosing column types), schema design, migrations and declarative schema files, RLS policies and the tests that verify them, indexes, triggers, database functions, queues and scheduled jobs (pg_cron, pgmq), vector/semantic search (pgvector), and restoring dumps (pg_restore) or importing data. Also load it when diagnosing slow queries, high CPU, timeouts, EXPLAIN plans, connection exhaustion, locking, bloat, or rows visible to the wrong user or tenant. This is not just a performance guide — schema, migration, security, and SQL authoring tasks need these rules too, even for a one-column change or a single query."
license: MIT
metadata:
  author: supabase
  version: "1.1.1"
  organization: Supabase
  date: January 2026
  abstract: Comprehensive Postgres performance optimization guide for developers using Supabase and Postgres. Contains performance rules across 8 categories, prioritized by impact from critical (query performance, connection management) to incremental (advanced features). Each rule includes detailed explanations, incorrect vs. correct SQL examples, query plan analysis, and specific performance metrics to guide automated optimization and code generation.
---

# Supabase Postgres Best Practices

Comprehensive performance optimization guide for Postgres, maintained by Supabase. Contains rules across 8 categories, prioritized by impact to guide automated query optimization and schema design.

## In fvoci

The references are written for Supabase. Where they assume it, this repository's own database comes first:

- One server role, `fvoci` (`LOGIN NOSUPERUSER NOBYPASSRLS`), uses the tables and owns none; another role owns them and migrates. There is no `anon`, `authenticated` or `service_role`, no `auth.uid()` and no PostgREST: no caller runs SQL of its own. The server checks permissions, and the store binds every value (`Scope`, `SqlFragment`, `crates/store/src/db/`).
- Row-level security is one policy, `org_wall`, on every table of an organization's rows (`ORG_TABLES`), enabled and forced: `org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid) OR (SELECT current_setting('fvoci.system', true)) = 'on'`. Each subselect is an InitPlan, read once a statement. Only the store sets the two settings, per transaction (`set_config(..., true)`); `crates/store/tests/store/tenancy_sources.rs` holds where.
- Identifiers are `uuid` (version 7, made by the server), JSON is `jsonb`, times are `timestamptz`, and a time that is not there is `NULL`, never `0`. The same schema runs on SQLite (`schema/sqlite/`), where every table is `STRICT`: identifiers and JSON are `TEXT`, truths are `INTEGER` 0 or 1, times are `INTEGER` milliseconds since the Unix epoch. The store binds a time as `Time`/`OptTime` and reads it with `Row::time`/`opt_time`, in milliseconds on both.
- A key between two tables of an organization begins with `org_id` (`(org_id, x) REFERENCES parent (org_id, id)`), and every foreign key has an index its lookup takes (`crates/store/tests/store/foreign_key_indexes.rs`): one that begins with its columns in any order, or with those of them that alone name one parent row (`x`, a board's identifier, without the organization), whole or kept to the rows where the key's column `IS NOT NULL`. So the stricter query in `references/schema-foreign-key-indexes.md` lists keys here that the gate counts as served.
- The server holds a session advisory lock on a connection of its own, so no pooler in transaction mode stands in front of the database.
- Every transaction of the store sets its own limits with its `BEGIN` (`TRANSACTION_LIMITS` in `crates/store/src/lib.rs`): `lock_timeout` 60s (a write held up by an operator's lock of a table may outlast the 15 seconds a shutdown waits; `file_storage_review::lock_handover` holds it) and `idle_in_transaction_session_timeout` 60s, local to it, beside `statement_timeout` where a read sets one (`db/execute.rs`). The migrator and the connection of the server's lock are no transaction of the store and wait as long as their work takes. `docker/compose.yaml` ends any session idle in a transaction for 5 minutes, loads `pg_stat_statements` (`track=top`; the view is in the database `postgres`, made by `docker/postgres/fvoci-role.sh`), and keeps lz4 TOAST and zstd WAL compression.
- The functions of the schema are the triggers': each is `SET search_path FROM CURRENT` (the schema it was made in, then `pg_temp`; a test's schema is its own) and `REVOKE ALL ... FROM PUBLIC`. The record of the migrations (`_sqlx_migrations`) is written by its owner alone: the baseline takes writes on it back from every other role in the transaction that records it. `crates/store/tests/store/postgres_catalog_security.rs` reads all of this, the role's flags and the wall from the catalog.
- The queues (`notification_outbox`, `search_outbox`) are worked by one server, the one holding the lock: due rows are read without a lock, and a row is taken off only if its `seq` is still the one read, skipping a row a write holds (`Scope::skipping_held`). The five tables written and emptied the most have autovacuum and analyze at 2% of their rows, and `sessions` also sets `fillfactor = 90` for HOT updates of `last_used_at`.

## When to Apply

Reference these guidelines when:
- Writing SQL queries or designing schemas
- Implementing indexes or query optimization
- Reviewing database performance issues
- Configuring connection pooling or scaling
- Optimizing for Postgres-specific features
- Working with Row-Level Security (RLS)

## Rule Categories by Priority

| Priority | Category | Impact | Prefix |
|----------|----------|--------|--------|
| 1 | Query Performance | CRITICAL | `query-` |
| 2 | Connection Management | CRITICAL | `conn-` |
| 3 | Security & RLS | CRITICAL | `security-` |
| 4 | Schema Design | HIGH | `schema-` |
| 5 | Concurrency & Locking | MEDIUM-HIGH | `lock-` |
| 6 | Data Access Patterns | MEDIUM | `data-` |
| 7 | Monitoring & Diagnostics | LOW-MEDIUM | `monitor-` |
| 8 | Advanced Features | LOW | `advanced-` |

## How to Use

Read individual rule files for detailed explanations and SQL examples:

```
references/query-missing-indexes.md
references/query-partial-indexes.md
references/_sections.md
```

Each rule file contains:
- Brief explanation of why it matters
- Incorrect SQL example with explanation
- Correct SQL example with explanation
- Optional EXPLAIN output or metrics
- Additional context and references
- Supabase-specific notes (when applicable)

## References

- https://www.postgresql.org/docs/current/
- https://supabase.com/docs
- https://wiki.postgresql.org/wiki/Performance_Optimization
- https://supabase.com/docs/guides/database/overview
- https://supabase.com/docs/guides/auth/row-level-security
