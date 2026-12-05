---
name: postgres-database-migration
description: |
  Use this skill for planning, testing, and safely executing PostgreSQL schema migrations — especially when working with production data or shared databases.

  **Trigger when user asks to:**
  - Test a schema migration before applying it to production
  - Add, remove, or rename columns safely on a live table
  - Change a column's data type without downtime
  - Add or drop indexes, constraints, or foreign keys on large tables
  - Understand which ALTER TABLE operations lock the table
  - Roll back a failed migration
  - Plan a zero-downtime migration strategy
  - Fork a database to test a migration safely

  **Keywords:** migration, schema change, ALTER TABLE, add column, drop column, rename column, change type, zero downtime, lock, AccessExclusiveLock, concurrent index, forking, rollback, backfill, deploy

  Covers: lock-level reference for every common DDL operation, safe migration patterns, fork-based testing, zero-downtime column changes, index creation, constraint addition, backfill strategies, pre/post-migration validation, and rollback planning.
license: Apache-2.0
---

# PostgreSQL migrations (cheat-sheet)

Changed by fvoci (Apache License 2.0, section 4(b)): condensed from timescale/pg-aiguide
`skills/postgres-database-migration` (see `NOTICE`, `LICENSE`); the fork-based testing
section is dropped and the repository's rules come first.

## In fvoci

- Migrations are sqlx's (`crates/store/src/schema/steps.rs`): forward only, each file in
  one transaction, run by `fvoci-server --migrate` under the server's lock while no server
  serves the database. `cargo xtask check` refuses a file outside `STEPS`, a number out of
  order, and `CONCURRENTLY`, `COMMIT;` or `ROLLBACK;` in a file. A mistake is undone by the
  next migration; there are no down scripts.
- Before launch a change folds into `0001_baseline.sql`; after it, a released migration is
  never edited (its checksum is recorded and a differing database is refused).
- The online patterns below (`NOT VALID` then `VALIDATE`, batched backfill, `CONCURRENTLY`)
  are for a table too large for one transaction with the server stopped: they become
  several migrations, each one transaction, or an operator's step outside them.
- One text for PostgreSQL 17–19: nothing only one major has. The store's tests hold the
  tables, `org_wall` on each of `ORG_TABLES`, keys that begin with `org_id`, an index per
  foreign key, `SET search_path FROM CURRENT` and `REVOKE ALL … FROM PUBLIC` on functions,
  and the autovacuum settings of churned tables (`postgres_catalog_security.rs`).
- The migrator's connection has no `lock_timeout`: a step that may wait behind a long
  transaction sets `SET LOCAL lock_timeout` itself.

## Locks

| Operation | Lock | Cost |
|---|---|---|
| `ADD COLUMN` nullable, or with a non-volatile default | AccessExclusive, brief | catalog only |
| `ADD COLUMN … DEFAULT` volatile (`gen_random_uuid()`, `clock_timestamp()`) | AccessExclusive | full rewrite (`now()` is stable: no rewrite) |
| `DROP COLUMN`, `RENAME`, `SET/DROP DEFAULT`, `DROP CONSTRAINT` | AccessExclusive, brief | catalog only |
| `ALTER COLUMN TYPE` | AccessExclusive | rewrite, except `varchar(n)`→wider or `text`, wider `numeric` precision |
| `SET NOT NULL` | AccessExclusive | full scan, skipped when a valid `CHECK (x IS NOT NULL)` exists |
| `ADD CHECK … NOT VALID` | AccessExclusive, brief | new rows only |
| `ADD FOREIGN KEY … NOT VALID` | ShareRowExclusive on both tables, brief | new rows only |
| `VALIDATE CONSTRAINT` | ShareUpdateExclusive | scans, reads and writes go on |
| `ADD CHECK/UNIQUE/FK` validated | AccessExclusive or ShareRowExclusive | scans while blocking writes |
| `CREATE INDEX` | Share | blocks writes for the whole build |
| `CREATE/DROP INDEX CONCURRENTLY` | ShareUpdateExclusive | not in a transaction; a failed build leaves an invalid index (`pg_index.indisvalid`) |
| `CREATE/DROP TRIGGER` | ShareRowExclusive, brief | |
| `CLUSTER`, `VACUUM FULL` | AccessExclusive | rewrite |

Any AccessExclusive waits for every transaction on the table, and every query after it
queues behind it: set `lock_timeout`, and `statement_timeout` as a safety net.

## Safe patterns

- **Column with a volatile default**: add nullable, `SET DEFAULT` for new rows, backfill in
  batches, then prove and set `NOT NULL`.
- **Type change**: new column, a trigger that keeps it in step, batched backfill, check
  `count(*) … IS DISTINCT FROM` is 0, then drop, rename and drop the trigger in one short
  transaction.
- **NOT NULL**: PostgreSQL 18+ `ADD CONSTRAINT … NOT NULL col NOT VALID` then `VALIDATE`;
  17: `CHECK (col IS NOT NULL) NOT VALID`, `VALIDATE`, `SET NOT NULL`, drop the check.
- **Foreign key / check**: `NOT VALID`, then `VALIDATE CONSTRAINT`.
- **Unique**: `CREATE UNIQUE INDEX CONCURRENTLY`, then `ADD CONSTRAINT … UNIQUE USING INDEX`.
- **Primary key**: `CHECK (new_id IS NOT NULL) NOT VALID`, validate, unique index
  concurrently, drop the old key, `PRIMARY KEY USING INDEX`, drop the check.
- **Drop a column** only after no released code reads it.
- **Backfill** in batches by key with a short transaction each, never one `UPDATE` of the
  table (`references/backfill-strategies.md`); watch replication lag.
- **Validate** before and after (`references/validation-queries.md`).

## Pitfalls

- Timing a migration on an empty table; test with realistic volumes.
- A retry loop with `BEGIN … EXCEPTION` makes subtransactions (SLRU contention under load).
- `VALIDATE CONSTRAINT` waits behind an anti-wraparound autovacuum: check
  `pg_stat_activity`.
