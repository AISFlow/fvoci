---
title: Optimize RLS Policies for Performance
impact: HIGH
impactDescription: 5-10x faster RLS queries with proper patterns
tags: rls, performance, security, optimization
---

## Optimize RLS Policies for Performance

Poorly written RLS policies can cause severe performance issues. Use subqueries and indexes strategically.

The examples are Supabase's: `auth.uid()` is its function that reads the caller's verified JWT, and `authenticated` its role for signed-in callers. The rule is any function's or setting's: fvoci's `org_wall` wraps each `current_setting(...)` in a `SELECT` for the same reason, and has neither name.

**Incorrect (function called for every row):**

```sql
create policy orders_policy on orders
  using (auth.uid() = user_id);  -- auth.uid() called per row!

-- With 1M rows, auth.uid() is called 1M times
```

**Correct (wrap functions in SELECT):**

```sql
create policy orders_policy on orders
  using ((select auth.uid()) = user_id);  -- Called once, cached

-- 100x+ faster on large tables
```

Use security definer functions for complex checks:

`SECURITY DEFINER` functions run with their owner's privileges, and so pass RLS on the tables they touch only when their owner does: a superuser, a role with `BYPASSRLS`, or the table's owner on a table without `FORCE ROW LEVEL SECURITY`. An owner without these (fvoci's roles are `NOBYPASSRLS`, and its tables force RLS) is held by the policies inside the function too: its lookups are filtered, and a policy that calls the function on its own table recurses. That bypass is what makes them useful for internal lookups, and dangerous if misused. Always include an explicit check of the caller's identity inside the function body, keep them in a non-exposed schema, and let only the roles whose policies call them execute them.

```sql
-- Create helper function in a private schema
create or replace function private.is_team_member(team_id bigint)
returns boolean
language sql
security definer
set search_path = ''
as $$
  select exists (
    select 1 from public.team_members
    -- always check the calling user's identity inside the function
    where team_id = $1 and user_id = (select auth.uid())
  );
$$;

-- Nobody executes it but the role the policy is evaluated for: a policy calls it
-- with that role's privileges, which need EXECUTE
revoke execute on function private.is_team_member(bigint) from PUBLIC;
grant execute on function private.is_team_member(bigint) to authenticated;

-- Use in policy: an indexed lookup, but still one per row: team_id is the outer
-- row's, so the subselect is no InitPlan run once
create policy team_orders_policy on orders
  using ((select private.is_team_member(team_id)));

-- For large scans, look up the user's teams once instead: a function of no outer
-- column (here returning setof bigint, the caller's team ids) is an InitPlan
create policy team_orders_policy_once on orders
  using (team_id = any (select private.teams_of_current_user()));
```

Always add indexes on columns used in RLS policies:

```sql
create index orders_user_id_idx on orders (user_id);
```

Reference: [RLS Performance](https://supabase.com/docs/guides/database/postgres/row-level-security#rls-performance-recommendations)
