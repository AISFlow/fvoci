<!--
  The question a guarded dialog asks before it closes (`close-guard.svelte.ts`):
  that what was typed is not saved, or that what is shown once was not copied
  and is gone for good once the dialog closes. "Cancel" keeps the dialog open,
  where it was, and so does "back": the question has its own entry in the
  history, over the dialog's.
-->
<script lang="ts">
  import ConfirmDialog from '$lib/components/confirm/ConfirmDialog.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';

  import type { CloseGuard } from './close-guard.svelte.ts';

  let { guard }: { guard: CloseGuard } = $props();

  closeOnBack(
    () => guard.asking,
    () => {
      guard.asking = false;
    },
  );
</script>

<ConfirmDialog
  bind:open={guard.asking}
  title={m.ui_close_guard_title()}
  description={guard.asked === 'secret' ? m.ui_close_guard_secret() : m.ui_close_guard_unsaved()}
  confirmLabel={m.ui_close_guard_leave()}
  destructive
  onConfirm={() => {
    guard.leave();
  }}
/>
