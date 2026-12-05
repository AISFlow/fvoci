---
name: svelte-code-writer
description: CLI tools for Svelte 5 documentation lookup and code analysis. MUST be used whenever creating, editing or analyzing any Svelte component (`.svelte`) or Svelte module (`.svelte.ts`/`.svelte.js`). If possible, this skill should be executed within the `svelte-file-editor` subagent for optimal results.
---

Source: sveltejs/ai-tools `tools/skills/svelte-code-writer`, condensed for this repository.

- Docs: `npx @sveltejs/mcp list-sections`, then `npx @sveltejs/mcp get-documentation "$state,$derived,$effect"`.
- Autofixer on one file while you work: `npx @sveltejs/mcp svelte-autofixer <path> --svelte-version <package.json's svelte>`
  (escape `$` as `\$` in inline code). `pnpm --filter web run check` runs it over every
  `.svelte`, `.svelte.ts` and `.svelte.js` under `apps/web/src` (`tools/lint/check-autofixer.ts`) and fails on any issue.
