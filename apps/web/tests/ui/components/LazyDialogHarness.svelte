<script lang="ts">
  import type { LazyChunk } from '$lib/chunk-reload.svelte.ts';
  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';

  import type { DialogControl } from './dialog-control.svelte.ts';
  import type LazySampleDialog from './LazySampleDialog.svelte';

  interface Props {
    chunk: LazyChunk<typeof LazySampleDialog>;
    control: DialogControl;
    backEntry?: boolean;
    label?: string;
  }

  let { chunk, control, backEntry = true, label = 'Loaded dialog' }: Props = $props();
</script>

<LazyDialog {chunk} {backEntry} bind:open={control.open}>
  {#snippet children(SampleDialog)}
    <SampleDialog bind:open={control.open} {label} />
  {/snippet}
</LazyDialog>
