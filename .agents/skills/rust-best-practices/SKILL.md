---
name: rust-best-practices
description: >-
  Write idiomatic, robust, maintainable Rust. Use this skill whenever you write, review,
  refactor, debug, or explain Rust code: new crates, modules, functions, structs, traits,
  error types, async code, unsafe or FFI code, Cargo.toml, tests, or rustdoc. Trigger on
  any mention of Rust, cargo, crates, .rs files, the borrow checker, lifetimes, traits,
  clippy, or rustfmt, even when the user does not ask for "best practices" or "idiomatic"
  code. Synthesized from the Google Rust Style Guide, the Rust API Guidelines,
  Effective Rust, Rust Design Patterns, and Microsoft's Pragmatic Rust Guidelines.
---

# Rust best practices (cheat-sheet)

Source: morganlinton/BeautifulRust `skills/rust-best-practices`, condensed for this
repository; digests of the five guides are in `references/`. What the workspace lints
(`[workspace.lints]` in `Cargo.toml`) and `cargo xtask check` already refuse is left out:
run `cargo xtask check` and fix what it reports; never silence a lint with `allow`, use
`#[expect(clippy::x, reason = "…")]` on the narrowest item.

## Fvoci rules (anti-slop)

- Parse, don't validate: turn input into a type that cannot hold a bad value once, at the
  edge (`TryFrom`, `FromStr`, serde into a struct), and pass that type on.
- No single-use traits or wrappers: a trait needs two implementations or a generic caller;
  a newtype needs an invariant or a meaning the raw type lacks.
- Plain domain names (`Invitation`, `Board`, `Mailer`): no `Nexus`, `Conduit`,
  `Orchestrator`, `Manager`, `Helper`, `Util`.
- Never swallow an error: no `.ok()`, `unwrap_or_default()`, `let _ =` or `map_err(|_| …)`
  that drops it. Handle it, return it, or log it with the reason it may be ignored.
- No change-detector tests: a test pins behavior a reader relies on, not a constant or the
  branches of the code it calls.
- Untyped JSON (`serde_json::Value`) stays out of signatures and fields: give it a struct,
  or a named newtype when the payload is JSON by nature.
- Environment variables are read in `fvoci_server::config` (or a program's `main.rs`) and
  named in `docs/configuration.md`.

## Mindset

- Rust-shaped code: `Result` for errors, ownership and `Drop` for resources, traits and
  enums for polymorphism, `Option` for absence. No `Deref`-to-base, factories, sentinels.
- Make invalid states unrepresentable: enums over bool flags, newtypes for units and IDs,
  fallible constructors that validate once.
- This is application code: concrete types, `&str`/`String`, `anyhow` with `.context`,
  no speculative generality.

## Ownership

- Unique ownership first; `Rc`/`Arc`/`RefCell`/`Mutex` only when sharing or interior
  mutability is the design. Keep them out of public signatures.
- Don't clone to quiet the borrow checker. In order: name a temporary or scope a borrow;
  split the expression; `mem::take`/`mem::replace`/`Option::take`; split the struct;
  clone small immutable data on purpose; indices into an owning `Vec` last.
- Take `&str`, `&[T]`, `&T`, `Option<&T>`; `impl AsRef<Path>` on read-only parameters,
  never on fields. Take `T` by value when you store or consume it. Return tuples or
  structs, not out-parameters.
- Owned data in structs; a lifetime on a type gets a descriptive name (`'src`).

## Types and API

- Naming: no `get_` prefix; `as_` free, `to_` costly, `into_` consuming; `new`,
  `with_capacity`, `try_new`, `from_x`; error types `ParseBoolError`; `is_empty` with `len`;
  don't repeat the module name (`foo::Id`).
- No `bool` parameters outside a private helper: a two-variant enum or two methods.
- `Option` for absence, data-carrying enums for "X only when Y", `PathBuf`/`Duration` over
  strings and integers.
- Derive what every field supports (`Clone`, `PartialEq`, `Eq`, `Hash`, `Default`, `Ord`
  when total); `Display` for anything read by people; `#[must_use]` where dropping is a bug.
  A hand-written `Ord` comes with matching `PartialEq` and `Hash`.
- Implement `From`/`TryFrom`/`FromStr`, never `Into` or an ad-hoc `from_str`. `Deref` only
  on smart pointers. No trait bounds on struct definitions.
- Builders past two optional parameters; group four loose arguments into types.
- Private by default; `pub(crate)` before `pub`. Concrete types, then generics, then
  `dyn Trait` wrapped in a struct. A free function when there is no receiver.
- Macros only when functions and generics cannot; `macro_rules!` over proc macros.
- Refactoring: keep public behavior and output bytes; preserve and flag quirks; pin
  untested behavior with a test first.

## Errors and panics

- `Option` when absence is normal, `Result` when the caller must know why, `panic!`/
  `expect("why")` only for a broken invariant. Never panic on bad input or catch a panic
  to continue.
- `expect` messages say why it cannot fail, with the values. `let Some(x) = … else`, never
  check-then-unwrap. A poisoned lock is fatal.
- Library errors: `thiserror` enum per cause, `Send + Sync + 'static`, `source()`,
  lowercase `Display` without trailing punctuation. `From` for `?`; `map_err` only to add
  context. Return a consumed argument inside the error.
- `Drop` never fails or blocks; offer `close(self) -> Result<()>`.

## Idioms

- Iterators for short pipelines; a `for` loop when the body is big. Collect into
  `Result<Vec<_>, E>`.
- Inline `format!("{name}")`; `write!` into a buffer on hot paths.
- Type annotations on `.into()`, `.parse()`, `.collect()`.
- Name drop guards (`let _guard`); `let _ =` drops at once.
- One `use` per module path; functions qualified by module (`mem::take`).
- Named `const` with a doc for every magic number. `tracing`, not `println!`.

## Concurrency and async

- Pin `Send` of public types and futures with a compile-time check. No `Rc` or `RefCell`
  borrow across `.await`.
- Channels over shared state. Short lock scopes; no user closures under a lock; never
  return a guard.
- `async fn` over `fn -> impl Future`. CPU-bound work goes to `spawn_blocking` or yields.

## Unsafe and FFI

- `unsafe` only for an abstraction safe code cannot express, a measured need, or FFI.
  `// SAFETY:` on every block, `# Safety` on every `unsafe fn`, the smallest module that
  can uphold it, Miri on it. No `transmute` for lifetimes, no `unsafe impl Send` to quiet
  the compiler. FFI: `#[repr(C)]`, `CString`/`CStr`, RAII for foreign pointers,
  `catch_unwind` at the boundary.

## Crates and dependencies

- Flat `crates/` workspace; a leaf module is named after its main item; group by use
  case, not by kind; no preludes; re-export by name.
- Every dependency costs build time and supply-chain risk; version ranges, `Cargo.lock`
  committed. Features are additive and bare-named; fakes behind `test-util`.

## Docs and comments

- First doc sentence is one line of about fifteen words. `# Errors`, `# Panics`,
  `# Safety` as they apply; examples use `?`, not `unwrap()`.
- Say what the signature cannot: preconditions, side effects, why. Comments explain why,
  never the story of an edit (that goes in the commit message).

## Tests

- Unit tests in `#[cfg(test)] mod tests`; integration tests in `tests/` for the public API.
- Test behavior and properties (round-trips, ordering, idempotence). Write the failing
  test before the fix. Assertions carry context: `assert_eq!(got, want, "{input:?}")`.

## Performance

- Measure first. Then `with_capacity`/`collect`, reused buffers, `Box<str>`/`Arc<str>` for
  long-lived immutables, batched work instead of per-item locks.

## References

Each is a digest of one source; read it for the reasoning behind a rule.

- `references/rust-api-guidelines.md` (https://rust-lang.github.io/api-guidelines/)
- `references/effective-rust.md` (https://www.lurklurk.org/effective-rust/)
- `references/rust-design-patterns.md` (https://rust-unofficial.github.io/patterns/)
- `references/microsoft-rust-guidelines.md` (https://microsoft.github.io/rust-guidelines/)
- `references/google-rust-style-guide.md` (https://google.github.io/styleguide/rustguide.html)
