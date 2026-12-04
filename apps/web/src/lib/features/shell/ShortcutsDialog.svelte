<!--
  Lazy boundary for the in-app keyboard shortcuts cheat-sheet dialog.
  Keeps `ShortcutsDialogBody.svelte` and `shortcuts-data.ts` out of the
  workspace shell and board static chunks until first intent prefetch or open.
-->
<script lang="ts">
  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';

  import { shortcutsDialogBodyChunk } from './dialog-chunks.ts';

  interface Props {
    open: boolean;
    /** Optional platform string override for tests (`navigator.platform` when omitted). */
    platform?: string | undefined;
    /** Optional chunk override for deterministic lazy-loading tests. */
    chunk?: typeof shortcutsDialogBodyChunk | undefined;
  }

  let { open = $bindable(), platform, chunk = shortcutsDialogBodyChunk }: Props = $props();
</script>

<LazyDialog {chunk} bind:open>
  {#snippet children(DialogBody)}
    <DialogBody bind:open {platform} />
  {/snippet}
</LazyDialog>
