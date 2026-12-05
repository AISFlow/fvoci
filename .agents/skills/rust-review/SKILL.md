---
name: rust-review
description: >-
  Review existing Rust code for idiom, API design, error handling, safety, and
  maintainability, and produce a prioritized report where every finding cites the rule it
  breaks and gives a concrete fix. Use this whenever the user asks to review, audit,
  critique, grade, or "check" Rust code, a crate, a module, a .rs file, a diff, or a pull
  request, or asks what is wrong with their Rust or how to make it more idiomatic, even if
  they don't say "review". Pairs with the rust-best-practices skill, which covers writing
  new code.
---

# Rust review (cheat-sheet)

Source: morganlinton/BeautifulRust `skills/rust-review`, condensed for this repository.
The rules are those of `rust-best-practices`; the repository's own review priorities are
the "Review Guidelines" of `AGENTS.md`. The output is a review, not a rewrite.

## Scope

- Review what was pointed at; for a diff, the changed lines and what they break.
- `cargo xtask check` (fmt, clippy with the workspace lints, docs, guards) catches the
  mechanical findings: run it, fold failures into one finding each, don't paste raw output.

## What to look for, in order

1. **Correctness and soundness**: `unsafe` without `// SAFETY:`, `transmute` for lifetimes,
   `unsafe impl Send`; panics on reachable paths (`expect`, indexing, wrapping casts,
   overflow); `Ord`/`PartialEq`/`Hash` that disagree; a guard held across `.await` or
   returned; user closures under a lock; destructors that fail or block; transactions that
   are not atomic; check-then-act races (TOCTOU); unbounded input or queries.
2. **Error handling**: errors swallowed (`.ok()`, `unwrap_or_default()`, `let _ =`,
   `map_err(|_| …)`); errors that lose the path or value that failed; panics for expected
   failures; `String`/`()` errors in a library API.
3. **API design**: `&String`/`&Vec<T>` parameters; `bool` parameters; ownership taken then
   cloned; `serde_json::Value` in a signature; single-use traits or wrappers; public
   fields that should be private; `get_` getters; names like `Manager`, `Nexus`,
   `Orchestrator`.
4. **Idiom**: clones that only quiet the borrow checker; check-then-unwrap; `HashMap`
   order leaking into output; markup escaped or parsed by hand.
5. **Docs and tests**: docs that restate the name; comments that narrate an edit; logic
   without tests; change-detector tests that restate constants or mirror branches.

## Report

~~~markdown
# Rust review: <what>

<One paragraph: what the code does, the verdict, the single most important fix, whether
`cargo xtask check` and the tests ran.>

## Must fix
### 1. <Title> (`src/file.rs:42`)
**Rule:** <rule and source: an API Guidelines code such as C-GETTER, an Effective Rust
item, a Microsoft code such as M-PANIC-ON-BUG, a clippy lint, or an AGENTS.md guideline>
**Problem:** <what is wrong and its consequence>
**Fix:**
```rust
<the smallest change>
```

## Should fix
## Consider
## What's already good
- <2–4 specific things>
~~~

- Must fix: a bug, a soundness hole, a reachable panic, a data leak across organizations.
  Should fix: a rule broken at a real cost. Consider: style and polish.
- Every finding has `file:line` (or `whole file`), a rule with its source, and the fix as
  the lines that change. Group repeats into one finding. A documented deliberate quirk goes
  under Consider with its trade-off. Keep it proportionate; "What's already good" is
  required.
