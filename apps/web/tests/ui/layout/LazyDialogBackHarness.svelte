<script lang="ts">
  import type { Component } from 'svelte';

  import type { LazyChunk } from '$lib/chunk-reload.svelte.ts';
  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';

  interface Props {
    chunk: LazyChunk<unknown>;
    backEntry?: boolean;
  }

  let { chunk, backEntry = true }: Props = $props();

  let open = $state(false);
  let childBackCloses = $state(0);
</script>

<button
  type="button"
  data-testid="open-lazy-dialog"
  onclick={() => {
    open = true;
  }}
>
  Open
</button>
<span data-testid="lazy-open-state">{String(open)}</span>
<span data-testid="child-back-closes">{childBackCloses}</span>

<LazyDialog {chunk} {backEntry} bind:open>
  {#snippet children(Loaded)}
    {@const Child = Loaded as Component<{ open: boolean; onBackClose: () => void }>}
    <Child
      bind:open
      onBackClose={() => {
        childBackCloses += 1;
      }}
    />
  {/snippet}
</LazyDialog>
