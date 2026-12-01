---
title: Set Appropriate Connection Limits
impact: CRITICAL
impactDescription: Prevent database crashes and memory exhaustion
tags: connections, max-connections, limits, stability
---

## Set Appropriate Connection Limits

Too many connections exhaust memory and degrade performance. Set limits based on available resources.

**Incorrect (unlimited or excessive connections):**

```sql
-- Default max_connections = 100, but often increased blindly
show max_connections;  -- 500 (way too high for 4GB RAM)

-- Each connection uses 1-3MB RAM
-- 500 connections * 2MB = 1GB just for connections!
-- Out of memory errors under load
```

**Correct (calculate based on resources):**

```sql
-- Formula: max_connections = (RAM in MB / 5MB per connection) - reserved
-- For 4GB RAM: (4096 / 5) - 10 = ~800 theoretical max
-- But practically, 100-200 is better for query performance

-- Recommended settings for 4GB RAM
alter system set max_connections = 100;
-- max_connections is read at server start only: the old limit holds until a
-- planned restart. After it, check: show max_connections;

-- Also set work_mem appropriately
alter system set work_mem = '8MB';
```

`work_mem` is no limit per connection: each sort or hash node of a query may use that much, each parallel worker too, and a hash up to `work_mem` × `hash_mem_multiplier` (2 by default). `8MB × 100 connections = 800MB` is the budget of one such node per connection, not a ceiling: a query with three hash joins run by three workers can take far more. Size `work_mem` from the sorts and hashes the busiest queries run at once, and watch `temp_files` in `pg_stat_database` for what spills.

Monitor connection usage:

```sql
select count(*), state from pg_stat_activity group by state;
```

Reference: [Database Connections](https://supabase.com/docs/guides/platform/performance#connection-management)
