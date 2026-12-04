<!--
  One part of the insights: its heading, its choices, its chart, and the
  list of the cards of the part pressed (`drill`). Where it has a chart, a
  button beside the heading saves the chart as an SVG file of its own.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  import DownloadIcon from '@lucide/svelte/icons/download';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';

  interface Props {
    title: string;
    testId: string;
    /** Saves the chart; none where the part has no chart. */
    onDownload?: (() => void) | undefined;
    controls?: Snippet | undefined;
    drill?: Snippet | undefined;
    children: Snippet;
  }

  let { title, testId, onDownload, controls, drill, children }: Props = $props();

  const uid = $props.id();
</script>

<section class="section" aria-labelledby="{uid}-title" data-testid={testId}>
  <div class="head">
    <h3 id="{uid}-title" class="text-base font-semibold">{title}</h3>
    {#if onDownload}
      <IconButton
        label={m.insights_download_svg({ title })}
        onclick={onDownload}
        data-testid="{testId}-svg"
      >
        <DownloadIcon />
      </IconButton>
    {/if}
  </div>
  {#if controls}
    <div class="controls">{@render controls()}</div>
  {/if}
  {@render children()}
  {@render drill?.()}
</section>

<style>
  .section {
    display: grid;
    gap: 0.75rem;
    min-width: 0;
    padding: 0.75rem;
    border: 1px solid var(--border);
    border-radius: 0.75rem;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    min-height: 2rem;
  }
  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 0.75rem;
  }
</style>
