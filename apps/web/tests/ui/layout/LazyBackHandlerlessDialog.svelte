<script lang="ts">
  import * as Dialog from '$lib/ui/dialog/index.js';

  interface Props {
    open: boolean;
  }

  let { open = $bindable() }: Props = $props();
</script>

<Dialog.Root bind:open>
  <Dialog.Content data-testid="lazy-handlerless-dialog">
    <Dialog.Header>
      <Dialog.Title>Handlerless dialog</Dialog.Title>
    </Dialog.Header>
    <button
      type="button"
      data-testid="close-handlerless-dialog"
      onclick={() => {
        open = false;
      }}
    >
      Close
    </button>
  </Dialog.Content>
</Dialog.Root>
