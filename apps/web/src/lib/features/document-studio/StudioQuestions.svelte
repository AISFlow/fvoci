<!--
  What the studio asks before changes not saved are let go of: closing a
  tab ("저장하지 않고 닫을까요?", whether a draft of them stays or not),
  leaving the studio where none would, and opening the newest version over
  them where none is kept. Each is open while what it asks about is set;
  Back takes the one open away (DocumentStudio.svelte).
-->
<script lang="ts">
  import ConfirmDialog from '$lib/components/confirm/ConfirmDialog.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';

  import type { StudioTab } from './studio-tabs.ts';

  interface Props {
    /** The tab asked about before it closes. */
    closing: StudioTab | undefined;
    /** Leaving the studio, asked about. */
    leaving: boolean;
    /** Opening the newest version of the document shown, asked about. */
    reloading: boolean;
    /** The name of the document of the tab asked about. */
    closingName: string;
    /** Whether that tab's changes would be lost, no draft being kept of them. */
    closingLost: boolean;
    onClose: () => void;
    onLeave: () => void;
    onReload: () => void;
  }

  let {
    closing = $bindable(),
    leaving = $bindable(),
    reloading = $bindable(),
    closingName,
    closingLost,
    onClose,
    onLeave,
    onReload,
  }: Props = $props();
</script>

<ConfirmDialog
  bind:open={
    () => closing !== undefined,
    (open) => {
      if (!open) closing = undefined;
    }
  }
  title={m.documentStudio_close_title({ name: closingName })}
  description={closingLost ? m.documentStudio_close_lost() : m.documentStudio_close_kept()}
  confirmLabel={m.documentStudio_close_confirm()}
  destructive
  onConfirm={onClose}
/>

<ConfirmDialog
  bind:open={leaving}
  title={m.documentStudio_leave_title()}
  description={m.documentStudio_close_lost()}
  confirmLabel={m.documentStudio_leave_confirm()}
  destructive
  onConfirm={() => {
    leaving = false;
    onLeave();
  }}
/>

<ConfirmDialog
  bind:open={reloading}
  title={m.documentStudio_reload_title()}
  description={m.documentStudio_reload_lost()}
  confirmLabel={m.documentStudio_reload_confirm()}
  destructive
  onConfirm={onReload}
/>
