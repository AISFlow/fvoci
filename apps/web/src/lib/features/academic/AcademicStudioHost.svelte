<!--
  Where a body's editor opens the academic studio from: the studio is
  fetched only on its first opening (`LazyDialog`), so no page carries its
  code before then. The page that draws bodies makes an
  `AcademicStudioOpener`, hands its `show` to its editors (`academic` of
  BodyEditor) and draws one of these with it.
-->
<script module lang="ts">
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  const studioChunk = new LazyChunk(() => import('./AcademicStudio.svelte'));
</script>

<script lang="ts">
  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';

  import type { AcademicStudioOpener } from './opener.svelte.ts';

  interface Props {
    opener: AcademicStudioOpener;
  }

  let { opener }: Props = $props();
</script>

<LazyDialog chunk={studioChunk} bind:open={opener.open}>
  {#snippet children(Studio)}
    <Studio bind:open={opener.open} {opener} />
  {/snippet}
</LazyDialog>
