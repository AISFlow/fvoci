<!--
  Where a body's editor opens the filing comparison studio: the studio is
  fetched only on its first opening (`LazyDialog`), so no page carries its
  code (its parser, its comparison, its exports, its samples) before then.
  The page that draws bodies makes a `FilingCompareOpener`, hands its `show`
  to its editors (`filing` of BodyEditor) and draws one of these with it.
-->
<script module lang="ts">
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  const studioChunk = new LazyChunk(() => import('./FilingCompareStudio.svelte'));
</script>

<script lang="ts">
  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';

  import type { FilingCompareOpener } from './opener.svelte.ts';

  interface Props {
    opener: FilingCompareOpener;
  }

  let { opener }: Props = $props();
</script>

<LazyDialog chunk={studioChunk} bind:open={opener.open}>
  {#snippet children(Studio)}
    <Studio bind:open={opener.open} {opener} />
  {/snippet}
</LazyDialog>
