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

# Postgres best practices (cheat-sheet)

Source: supabase/agent-skills `skills/supabase-postgres-best-practices` (MIT, by
Supabase), condensed for this repository. Each rule is a file
`references/<prefix>-<name>.md` with a wrong and a right example.

## In fvoci

The references assume Supabase; here the repository comes first.

- No `anon`, `authenticated`, `service_role`, `auth.uid()` or PostgREST: one server role
  `fvoci` uses the tables and owns none, no caller runs SQL of its own, the server checks
  permissions and the store binds every value (`Scope`, `SqlFragment`, `crates/store/src/db/`).
- Row-level security is the one policy `org_wall` on every table of `ORG_TABLES`, enabled
  and forced, reading `fvoci.org`/`fvoci.system` through subselects (one InitPlan a
  statement). Only the store sets the two settings, per transaction.
- PostgreSQL 17–19; `uuid` v7 from `fvoci_model::new_id()`, `jsonb`, `timestamptz`, NULL
  for a missing time (`Time`/`OptTime`).
- A foreign key counts as served by an index that begins with its columns in any order, or
  with those that alone name the parent row, whole or partial on `IS NOT NULL`: the
  stricter query of `schema-foreign-key-indexes` lists keys here that the gate accepts.
- The server holds a session advisory lock on its own connection: no pooler in
  transaction mode in front of the database.
- Each store transaction sets its own `lock_timeout` and
  `idle_in_transaction_session_timeout` (`TRANSACTION_LIMITS`, `crates/store/src/lib.rs`).
- Queues (`notification_outbox`, `search_outbox`) are worked by the server holding the
  lock, skipping rows a write holds (`Scope::skipping_held`).
- The store's tests read the role, the wall, keys and indexes, function settings and
  autovacuum from the catalog (`crates/store/tests/store/`): `tenancy_tables.rs`,
  `tenancy_sources.rs`, `foreign_key_indexes.rs`, `postgres_catalog_security.rs`.

## Rules by priority

| Prefix: category | Impact | Rules (`references/<prefix>-<rule>.md`) |
|---|---|---|
| `query`: Query performance | CRITICAL | `composite-indexes`, `covering-indexes`, `index-types`, `missing-indexes`, `partial-indexes` |
| `conn`: Connections | CRITICAL | `idle-timeout`, `limits`, `pooling`, `prepared-statements` |
| `security`: Security and RLS | CRITICAL | `privileges`, `rls-basics`, `rls-performance` |
| `schema`: Schema | HIGH | `constraints`, `data-types`, `foreign-key-indexes`, `lowercase-identifiers`, `partitioning`, `primary-keys` |
| `lock`: Concurrency and locking | MEDIUM-HIGH | `advisory`, `deadlock-prevention`, `short-transactions`, `skip-locked` |
| `data`: Data access | MEDIUM | `batch-inserts`, `n-plus-one`, `pagination`, `upsert` |
| `monitor`: Monitoring | LOW-MEDIUM | `explain-analyze`, `pg-stat-statements`, `vacuum-analyze` |
| `advanced`: Advanced | LOW | `full-text-search`, `jsonb-indexing` |
