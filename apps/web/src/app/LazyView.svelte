<!--
  Renders a `LazyChunk` once its module arrives, showing the standard loading
  placeholder on first fetch and a retry button if the network dropped.
-->
<script lang="ts" generics="T">
  import { untrack, type Snippet } from 'svelte';

  import { reloadForNewVersion, staleBuild, type LazyChunk } from '$lib/chunk-reload.svelte.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    chunk: LazyChunk<T>;
    /** Full-viewport fallback when rendered directly inside `#app` (`page.attach`). */
    fullPage?: boolean;
    /** Invisible overlay/notice host: render nothing while pending or failed instead of a layout box. */
    quiet?: boolean;
    children: Snippet<[T]>;
  }

  let { chunk, fullPage = false, quiet = false, children }: Props = $props();

  $effect.pre(() => {
    const current = chunk;
    untrack(() => {
      current.ensure();
    });
  });
</script>

{#if chunk.value}
  {@render children(chunk.value)}
{:else if quiet}
  <!-- Invisible host (`TimeHost`, `PasswordNoticeHost`): draws nothing until loaded. -->
{:else if chunk.failed}
  <div class={['grid place-items-center p-6 text-center', fullPage ? 'min-h-dvh' : 'h-full']}>
    <div>
      <p class="text-muted-foreground" role="alert">
        {staleBuild.detected ? m.app_new_version() : m.app_problem_load()}
      </p>
      <Button
        class={['mt-4 roomy:min-h-touch', !staleBuild.detected && chunk.loading && 'opacity-60']}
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
  <div class={['grid place-items-center p-6', fullPage ? 'min-h-dvh' : 'h-full']}>
    <p class="text-muted-foreground" role="status">{m.app_loading()}</p>
  </div>
{/if}
