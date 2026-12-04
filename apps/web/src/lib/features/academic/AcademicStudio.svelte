<!--
  The academic table and citation studio, opened from a body's slash menu
  (`/` then "Academic table or citation") and loaded only then
  (AcademicStudioHost.svelte): three tabs, data, table and citations, over
  the state of the body it was opened from (`studioFor`, by the body's id),
  so a second table or a second citation in the same body needs nothing
  loaded again, even after the body's editor was made anew. What it builds
  goes into the body it was opened from (through its editor now), to the
  clipboard, or into files saved by the browser; nothing leaves the page
  otherwise.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import * as Dialog from '$lib/ui/dialog/index.js';
  import * as Tabs from '$lib/ui/tabs/index.js';

  import CitationPanel from './CitationPanel.svelte';
  import DataPanel from './DataPanel.svelte';
  import TablePanel from './TablePanel.svelte';
  import type { AcademicStudioOpener } from './opener.svelte.ts';
  import { studioFor } from './studio.svelte.ts';

  interface Props {
    open: boolean;
    /** The body the studio was opened from, and its editor now. */
    opener: AcademicStudioOpener;
  }

  let { open = $bindable(), opener }: Props = $props();

  const studio = $derived(studioFor(opener));
  const editor = $derived(opener.editor);
  /** What came of the last action; emptied whenever the studio opens or closes. */
  let said = $derived(open ? '' : '');
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    class="flex max-h-[calc(100dvh-2rem-var(--safe-top)-var(--safe-bottom)-var(--keyboard))] flex-col gap-3 overflow-hidden sm:max-w-3xl"
    data-testid="academic-studio"
  >
    <Dialog.Header class="pr-8">
      <Dialog.Title>{m.academic_title()}</Dialog.Title>
      <Dialog.Description>{m.academic_description()}</Dialog.Description>
    </Dialog.Header>
    <Tabs.Root bind:value={studio.tab} class="flex min-h-0 min-w-0 flex-1 flex-col gap-3">
      <Tabs.List class="w-full shrink-0">
        <Tabs.Trigger value="data" class="roomy:min-h-touch">
          {m.academic_tab_data()}
        </Tabs.Trigger>
        <Tabs.Trigger value="table" class="roomy:min-h-touch">
          {m.academic_tab_table()}
        </Tabs.Trigger>
        <Tabs.Trigger value="cite" class="roomy:min-h-touch">
          {m.academic_tab_cite()}
        </Tabs.Trigger>
      </Tabs.List>
      <div class="min-h-0 min-w-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain pr-1">
        <Tabs.Content value="data">
          <DataPanel {studio} />
        </Tabs.Content>
        <Tabs.Content value="table">
          <TablePanel {studio} {editor} onSaid={(text: string) => (said = text)} />
        </Tabs.Content>
        <Tabs.Content value="cite">
          <CitationPanel {studio} {editor} onSaid={(text: string) => (said = text)} />
        </Tabs.Content>
      </div>
    </Tabs.Root>
    <p
      role="status"
      class="min-h-6 shrink-0 text-sm text-muted-foreground"
      data-testid="academic-status"
    >
      {said}
    </p>
  </Dialog.Content>
</Dialog.Root>
