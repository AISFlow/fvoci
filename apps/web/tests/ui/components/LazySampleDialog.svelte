<script lang="ts">
  import * as Dialog from '$lib/ui/dialog/index.js';

  let {
    open = $bindable(),
    label = 'Loaded dialog',
    cardDialog = false,
  }: { open: boolean; label?: string; cardDialog?: boolean } = $props();
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    showCloseButton={false}
    data-testid="loaded-dialog"
    data-card-dialog={cardDialog ? '' : undefined}
  >
    <Dialog.Header>
      <Dialog.Title>{label}</Dialog.Title>
    </Dialog.Header>
  </Dialog.Content>
</Dialog.Root>
