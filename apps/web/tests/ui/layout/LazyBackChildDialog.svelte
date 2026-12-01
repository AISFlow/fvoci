<script lang="ts">
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import * as Dialog from '$lib/ui/dialog/index.js';

  interface Props {
    open: boolean;
    onBackClose: () => void;
  }

  let { open = $bindable(), onBackClose }: Props = $props();

  closeOnBack(
    () => open,
    () => {
      open = false;
      onBackClose();
    },
  );
</script>

<Dialog.Root bind:open>
  <Dialog.Content data-testid="lazy-child-dialog">
    <Dialog.Header>
      <Dialog.Title>Child dialog</Dialog.Title>
    </Dialog.Header>
  </Dialog.Content>
</Dialog.Root>
