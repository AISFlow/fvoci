<!--
  Inline body for an already-open popover or bottom sheet whose inner panel is
  backed by a `LazyChunk`: keeps the surrounding surface open immediately on
  click (so Escape, outside-click, and `closeOnBack` work during download) and
  shows loading or retry/reload feedback without auto-fetching while closed.
-->
<script lang="ts" generics="T">
  import type { Snippet } from 'svelte';

  import { reloadForNewVersion, staleBuild, type LazyChunk } from '$lib/chunk-reload.svelte.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    chunk: LazyChunk<T>;
    loadingLabel?: string;
    children: Snippet<[T]>;
  }

  let { chunk, loadingLabel, children }: Props = $props();
</script>

{#if chunk.value}
  {@render children(chunk.value)}
{:else if chunk.failed}
  <div class="grid place-items-center p-4 text-center">
    <div>
      <p class="text-sm text-muted-foreground" role="alert">
        {staleBuild.detected ? m.app_new_version() : m.app_problem_load()}
      </p>
      <Button
        size="sm"
        class={['mt-3 roomy:min-h-touch', !staleBuild.detected && chunk.loading && 'opacity-60']}
        aria-busy={!staleBuild.detected && chunk.loading ? true : undefined}
        aria-disabled={!staleBuild.detected && chunk.loading ? true : undefined}
        onclick={() => {
          if (staleBuild.detected) void reloadForNewVersion();
          else chunk.retry();
        }}
      >
        {staleBuild.detected ? m.app_reload() : m.app_retry()}
      </Button>
    </div>
  </div>
{:else}
  <p class="p-4 text-sm text-muted-foreground" role="status">
    {loadingLabel ?? m.app_loading()}
  </p>
{/if}
