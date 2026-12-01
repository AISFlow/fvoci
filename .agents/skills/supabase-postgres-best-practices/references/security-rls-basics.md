---
title: Enable Row Level Security for Multi-Tenant Data
impact: CRITICAL
impactDescription: Database-enforced tenant isolation, prevent data leaks
tags: rls, row-level-security, multi-tenant, security
---

## Enable Row Level Security for Multi-Tenant Data

Row Level Security (RLS) enforces data access at the database level, ensuring users only see their own data.

**Incorrect (application-level filtering only):**

```sql
-- Relying only on application to filter
select * from orders where user_id = $current_user_id;

-- Bug or bypass means all data is exposed!
select * from orders;  -- Returns ALL orders
```

**Correct (database-enforced RLS):**

```sql
-- Enable RLS on the table
alter table orders enable row level security;

-- Create policy for users to see only their orders
create policy orders_user_policy on orders
  for all
  -- NULLIF: once a local setting ends, the setting reads '' rather than nothing
  using (user_id = (select nullif(current_setting('app.current_user_id', true), ''))::bigint);

-- Force RLS even for table owners
alter table orders force row level security;

-- Set user context and query: for this transaction only, at the start of every
-- request, so that a pooled connection never keeps the last request's user
begin;
select set_config('app.current_user_id', '123', true);  -- like SET LOCAL
select * from orders;  -- Only returns orders for user 123
commit;
```

A setting is no proof of who the caller is: any role that runs SQL can set it. Such a policy holds only where no untrusted caller runs SQL of its own (the server alone connects, and binds every value), or where the identity comes from something the caller cannot change, as `auth.uid()` below. fvoci's policy, `org_wall`, works this way with `fvoci.org`, which only its store sets, per transaction.

Policy for authenticated role (Supabase, whose `auth.uid()` reads the verified JWT):

```sql
create policy orders_user_policy on orders
  for all
  to authenticated
  using (user_id = auth.uid());
```

Reference: [Row Level Security](https://supabase.com/docs/guides/database/postgres/row-level-security)
