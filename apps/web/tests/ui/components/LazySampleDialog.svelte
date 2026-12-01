<script lang="ts">
  import * as Dialog from '$lib/ui/dialog/index.js';

  let { open = $bindable(), label = 'Loaded dialog' }: { open: boolean; label?: string } = $props();
</script>

<Dialog.Root bind:open>
  <Dialog.Content showCloseButton={false} data-testid="loaded-dialog">
    <Dialog.Header>
      <Dialog.Title>{label}</Dialog.Title>
    </Dialog.Header>
  </Dialog.Content>
</Dialog.Root>
