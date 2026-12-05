<!--
  Where a board opens the R&R studio from ("…" of its view, "R&R studio"):
  the studio is fetched only on its first opening (`LazyDialog`), so no
  board carries its code before then. The board page draws one of these
  with the board shown and whether the studio is open.
-->
<script module lang="ts">
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  const studioChunk = new LazyChunk(() => import('./AcademicRnrStudio.svelte'));
</script>

<script lang="ts">
  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';
  import type { BoardStore } from '$lib/state/board.svelte.ts';

  interface Props {
    open: boolean;
    board: BoardStore;
  }

  let { open = $bindable(), board }: Props = $props();
</script>

<LazyDialog chunk={studioChunk} bind:open>
  {#snippet children(Studio)}
    <Studio bind:open {board} />
  {/snippet}
</LazyDialog>
