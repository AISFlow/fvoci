---
name: svelte-core-bestpractices
description: Guidance on writing fast, robust, modern Svelte code. Load this skill whenever in a Svelte project and asked to write/edit or analyze a Svelte component or module. Covers reactivity, event handling, styling, integration with libraries and more.
---

# Svelte 5 (cheat-sheet)

Source: sveltejs/ai-tools `tools/skills/svelte-core-bestpractices`, condensed for this
repository; `references/` holds the Svelte docs the links point to. Runes mode only;
`pnpm --filter web run check` runs svelte-check, ESLint and the autofixer.

## Fvoci rules (anti-slop)

- Parse, don't validate: read server data once into a typed value (`src/lib/api/convert.ts`)
  and pass that type on; no `as` casts of unchecked JSON.
- No single-use wrappers, helper modules or abstractions around one call site.
- Plain domain names: no `Nexus`, `Conduit`, `Orchestrator`, `Manager`, `Helper`.
- Never swallow an error: no empty `catch {}`, no comment-only catch, no `.catch(() => {})`,
  no `void` on a promise whose failure matters. Show it, retry, or return a value the
  caller tells apart from success.
- No change-detector tests that restate constants or mirror branches.
- Markup is escaped by one shared escaper or the DOM and parsed with `DOMParser` or the
  editor's schema, never with chained `.replace` or regular expressions over tags.
- A comment says why the code is as it is, never the story of the edit.

## Runes

- `$state` only for values the template, a `$derived` or an `$effect` reads. Large objects
  that are only reassigned (API responses): `$state.raw`.
- Compute with `$derived(expr)` (or `$derived.by(fn)`), never by assigning in an `$effect`.
  Deriveds are writable and re-evaluate when their inputs change; their objects are not
  deeply reactive.
- `$effect` is an escape hatch. A library to sync: [`{@attach}`](references/attach.md). A user
  action: the event handler or a [function binding](references/bind.md). Debugging:
  [`$inspect`](references/inspect.md), `$inspect.trace(label)` first in an effect. Something
  outside Svelte: [`createSubscriber`](references/svelte-reactivity.md). Effects don't run on
  the server: no `if (browser)` inside one.
- Props change: anything computed from a prop is `$derived`.

## Template

- Events are attributes (`onclick`, `{onclick}`, spreads); `<svelte:window>` and
  `<svelte:document>` for global listeners, not `onMount` or `$effect`.
- [Snippets](references/snippet.md) and [`{@render}`](references/render.md) instead of slots.
- [Keyed each](references/each.md) with a key that identifies the item, never the index; no
  destructuring when binding to the item.
- `#key` remounts everything inside: use it for transitions, not to re-run script code.
- CSS from JS with `style:--name={value}`; style a child through custom properties
  (`<Child --color="red" />`), `:global` only for a library's component.
- Context (`createContext`) over state in a shared module.
- [Await expressions](references/await-expressions.md) and
  [hydratable](references/hydratable.md) need `experimental.async`.

## Legacy to avoid

`$state` not implicit `let`; `$derived`/`$effect` not `$:`; `$props` not `export let`,
`$$props`, `$$restProps`; `onclick` not `on:click`; snippets not `<slot>`/`$$slots`/
`<svelte:fragment>`; `<Component>` not `<svelte:component>`; self-import not
`<svelte:self>`; classes with `$state` fields not stores; `{@attach}` not `use:`; clsx
arrays/objects in `class` not `class:`.
