<!--
  Toggles document content between the default reading column (`max-w-3xl`, 768px)
  and full container width (`max-w-none`) across Wiki, Course, Diary, and Card views.
  Hidden on `compact` mobile screens, and wherever the document's box is no wider
  than the reading column (`reading-column:`, app.css): there it would change nothing.
-->
<script lang="ts">
  import MoveHorizontalIcon from '@lucide/svelte/icons/move-horizontal';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { paneWidths } from '$lib/layout/pane-widths.svelte.ts';
  import { page } from '$lib/layout/room.svelte.ts';
</script>

{#if page.stage !== 'compact'}
  <IconButton
    label={m.content_wide_width()}
    aria-pressed={paneWidths.wideContent}
    data-testid="wide-content-toggle"
    class={[
      'reading-column:hidden',
      paneWidths.wideContent ? 'text-primary' : 'text-muted-foreground',
    ]}
    onclick={() => {
      paneWidths.toggleWideContent();
    }}
  >
    <MoveHorizontalIcon aria-hidden="true" />
  </IconButton>
{/if}
