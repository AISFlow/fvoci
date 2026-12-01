<script lang="ts">
  import type { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  import LazyView from '../../../src/app/LazyView.svelte';
  import type LazySampleView from './LazySampleView.svelte';

  interface Props {
    chunk: LazyChunk<typeof LazySampleView>;
    fullPage?: boolean;
  }

  let { chunk, fullPage = false }: Props = $props();
</script>

<LazyView {chunk} {fullPage}>
  {#snippet children(SampleView)}
    <SampleView />
  {/snippet}
</LazyView>
