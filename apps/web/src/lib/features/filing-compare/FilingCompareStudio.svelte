<!--
  The filing comparison studio, opened from a body's slash menu (`/` then
  "Compare filings") and loaded only then (FilingCompareHost.svelte): two
  tabs, the filings of the two years and the comparison, over the state of
  the body it was opened from (`filingStudioFor`, by the body's id), so it
  keeps what was compared across the body's editor made anew. What it
  makes goes into that body (through its editor now) or into files saved
  by the browser; nothing leaves the page otherwise.
-->
<script lang="ts">
  import XIcon from '@lucide/svelte/icons/x';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import * as Dialog from '$lib/ui/dialog/index.js';
  import * as Tabs from '$lib/ui/tabs/index.js';

  import ComparisonPanel from './ComparisonPanel.svelte';
  import type { FilingCompareOpener } from './opener.svelte.ts';
  import SourcesPanel from './SourcesPanel.svelte';
  import { filingStudioFor } from './studio.svelte.ts';

  interface Props {
    open: boolean;
    /** The body the studio was opened from, and its editor now. */
    opener: FilingCompareOpener;
  }

  let { open = $bindable(), opener }: Props = $props();

  const studio = $derived(filingStudioFor(opener));
  const editor = $derived(opener.editor);
  /** What came of the last action; emptied whenever the studio opens or closes, or compares anew. */
  let said = $derived(open && studio.comparison !== undefined ? '' : '');
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    class="filing-studio flex max-h-[calc(100dvh-2rem-var(--safe-top)-var(--safe-bottom)-var(--keyboard))] flex-col gap-3 overflow-hidden sm:max-w-3xl"
    data-testid="filing-studio"
    showCloseButton={false}
  >
    <Dialog.Header class="pr-10 roomy:pr-12">
      <Dialog.Title>{m.filing_title()}</Dialog.Title>
      <Dialog.Description>{m.filing_description()}</Dialog.Description>
    </Dialog.Header>
    <Tabs.Root bind:value={studio.tab} class="flex min-h-0 min-w-0 flex-1 flex-col gap-3">
      <Tabs.List class="w-full shrink-0">
        <Tabs.Trigger value="sources" class="roomy:min-h-touch">
          {m.filing_tab_sources()}
        </Tabs.Trigger>
        <Tabs.Trigger value="compare" class="roomy:min-h-touch">
          {m.filing_tab_compare()}
        </Tabs.Trigger>
      </Tabs.List>
      <div class="min-h-0 min-w-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain pr-1">
        <Tabs.Content value="sources">
          <SourcesPanel {studio} />
        </Tabs.Content>
        <Tabs.Content value="compare">
          <ComparisonPanel {studio} {editor} onSaid={(text: string) => (said = text)} />
        </Tabs.Content>
      </div>
    </Tabs.Root>
    <p
      role="status"
      class="min-h-6 shrink-0 text-sm text-muted-foreground"
      data-testid="filing-status"
    >
      {said}
    </p>
    <!-- Its own close, last as the dialog's is, as large as a finger needs where the pointer is coarse. -->
    <IconButton
      label={m.ui_close()}
      class="absolute top-1 right-1"
      data-testid="filing-close"
      onclick={() => (open = false)}
    >
      <XIcon aria-hidden="true" />
    </IconButton>
  </Dialog.Content>
</Dialog.Root>

<style>
  /* Wider than the other studios on a wide screen, for the redline side by side (scoped to the lazy chunk). */
  @media (min-width: 64rem) {
    :global(.filing-studio) {
      max-width: 60rem;
    }
  }
</style>
