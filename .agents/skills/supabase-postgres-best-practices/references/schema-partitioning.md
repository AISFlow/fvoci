---
title: Partition Large Tables for Better Performance
impact: MEDIUM-HIGH
impactDescription: 5-20x faster queries and maintenance on large tables
tags: partitioning, large-tables, time-series, performance
---

## Partition Large Tables for Better Performance

Partitioning splits a large table into smaller pieces, improving query performance and maintenance operations.

**Incorrect (single large table):**

```sql
create table events (
  id bigint generated always as identity,
  created_at timestamptz,
  data jsonb
);

-- 500M rows, queries scan everything
select * from events where created_at > '2024-01-01';  -- Slow
vacuum events;  -- Takes hours (a plain VACUUM lets reads and writes go on;
                -- VACUUM FULL is the one that locks the table)
```

**Correct (partitioned by time range):**

```sql
create table events (
  id bigint generated always as identity,
  created_at timestamptz not null,
  data jsonb
) partition by range (created_at);

-- Create partitions for each month
create table events_2024_01 partition of events
  for values from ('2024-01-01') to ('2024-02-01');

create table events_2024_02 partition of events
  for values from ('2024-02-01') to ('2024-03-01');

-- An insert outside every partition fails: make next months' partitions ahead of
-- time (a scheduled job, or pg_partman), and keep a default partition for what
-- still falls outside, kept empty by moving its rows into new partitions
create table events_default partition of events default;

-- Queries only scan relevant partitions
select * from events where created_at > '2024-01-15';  -- Only scans events_2024_01+

-- Drop old data without a DELETE of every row: detach the partition, then drop it.
-- DETACH ... CONCURRENTLY (PG 14+, outside a transaction block, and not while
-- there is a default partition) waits for queries instead of locking the parent;
-- a plain DETACH or DROP takes an ACCESS EXCLUSIVE lock on the parent, which
-- waits for every running query on events and holds back the ones after it
alter table events detach partition events_2023_01 concurrently;
drop table events_2023_01;
```

When to partition:

- Tables > 100M rows
- Time-series data with date-based queries
- Need to efficiently drop old data

Reference: [Table Partitioning](https://www.postgresql.org/docs/current/ddl-partitioning.html)
