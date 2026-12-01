---
title: Use tsvector for Full-Text Search
impact: MEDIUM
impactDescription: 100x faster than LIKE, with ranking support
tags: full-text-search, tsvector, gin, search
---

## Use tsvector for Full-Text Search

A `LIKE` with a leading wildcard (`'%term%'`) can use no B-tree index. A prefix pattern (`'term%'`) can, with a `text_pattern_ops` index or under the C collation, and a `pg_trgm` GIN or GiST index serves `'%term%'` too. To search for words, full-text search with tsvector is orders of magnitude faster, and ranks what it finds.

**Incorrect (LIKE pattern matching):**

```sql
-- A leading wildcard: no B-tree index helps, every row is scanned
select * from articles where content like '%postgresql%';

-- Case-insensitive makes it worse
select * from articles where lower(content) like '%postgresql%';
```

**Correct (full-text search with tsvector):**

```sql
-- Add tsvector column and index
alter table articles add column search_vector tsvector
  generated always as (to_tsvector('english', coalesce(title,'') || ' ' || coalesce(content,''))) stored;

create index articles_search_idx on articles using gin (search_vector);

-- Fast full-text search
select * from articles
where search_vector @@ to_tsquery('english', 'postgresql & performance');

-- With ranking
select *, ts_rank(search_vector, query) as rank
from articles, to_tsquery('english', 'postgresql') query
where search_vector @@ query
order by rank desc;
```

Search multiple terms:

```sql
-- Name the configuration of the indexed tsvector ('english' above); without it
-- the query takes the session's default_text_search_config, and may not match.

-- AND: both terms required
to_tsquery('english', 'postgresql & performance')

-- OR: either term
to_tsquery('english', 'postgresql | mysql')

-- Prefix matching
to_tsquery('english', 'post:*')
```

Reference: [Full Text Search](https://supabase.com/docs/guides/database/full-text-search)
