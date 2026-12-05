<!--
  The journal R&R studio of a board, loaded on its first opening
  (AcademicRnrStudioHost.svelte): three tabs. "Import letter" reads a
  decision letter (pasted, a file, or the sample) into items to correct and
  add to the board as cards; "Coverage" shows how far each source's items
  are answered, from the board's cards and their bodies; "Response letter"
  compiles the point-by-point letter into LaTeX, Word, Hangul or Markdown.
  Everything is read and made in the browser: the letter goes nowhere but
  into the board's cards, and the files only to the reader's disk.

  The bodies of the R&R cards are read when a tab that needs them is shown
  and when asked again; a reading begun later, or the studio closed, lets an
  earlier one's answer go.
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import XIcon from '@lucide/svelte/icons/x';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { BoardStore } from '$lib/state/board.svelte.ts';
  import * as Dialog from '$lib/ui/dialog/index.js';
  import * as Tabs from '$lib/ui/tabs/index.js';

  import { entriesOf } from './coverage.ts';
  import ImportPanel from './ImportPanel.svelte';
  import LetterPanel from './LetterPanel.svelte';
  import MatrixPanel from './MatrixPanel.svelte';
  import { namesOf, studioFor, type StudioTab } from './studio.svelte.ts';

  interface Props {
    open: boolean;
    board: BoardStore;
  }

  let { open = $bindable(), board }: Props = $props();

  const studio = $derived(studioFor(board));
  const properties = $derived(board.board?.cardProperties ?? []);
  const names = $derived(namesOf(board));
  const entries = $derived(entriesOf(board.realCards, properties, studio.bodies, names));
  /** What came of the last action; emptied whenever the studio opens. */
  let said = $state('');

  function readBodies(): void {
    void studio.readBodies(
      board,
      entries.map((entry) => entry.cardId),
    );
  }

  /** Each time the studio opens (its content is made): bodies read where the tab shown needs them. */
  function opened(): () => void {
    untrack(() => {
      said = '';
      if (studio.tab !== 'import') readBodies();
    });
    const shown = studio;
    return () => {
      shown.stop();
    };
  }

  function choose(tab: StudioTab): void {
    studio.tab = tab;
    if (tab !== 'import') readBodies();
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    {@attach opened}
    class="flex max-h-[calc(100dvh-2rem-var(--safe-top)-var(--safe-bottom)-var(--keyboard))] flex-col gap-3 overflow-hidden sm:max-w-3xl"
    data-testid="rnr-studio"
    showCloseButton={false}
  >
    <Dialog.Header class="flex-row items-start gap-2">
      <div class="grid min-w-0 flex-1 gap-1.5">
        <Dialog.Title>{m.rnr_title()}</Dialog.Title>
        <Dialog.Description>{m.rnr_description()}</Dialog.Description>
      </div>
      <!-- The window's own close is too small for a finger: this one grows to a touch's size. -->
      <Dialog.Close>
        {#snippet child({ props }: { props: Record<string, unknown> })}
          <IconButton {...props} label={m.ui_close()} class="-mt-1 -mr-1 shrink-0">
            <XIcon />
          </IconButton>
        {/snippet}
      </Dialog.Close>
    </Dialog.Header>
    <Tabs.Root
      bind:value={
        () => studio.tab,
        (tab: StudioTab) => {
          choose(tab);
        }
      }
      class="flex min-h-0 min-w-0 flex-1 flex-col gap-3"
    >
      <Tabs.List class="w-full shrink-0">
        <Tabs.Trigger value="import" class="roomy:min-h-touch">{m.rnr_tab_import()}</Tabs.Trigger>
        <Tabs.Trigger value="matrix" class="roomy:min-h-touch">{m.rnr_tab_matrix()}</Tabs.Trigger>
        <Tabs.Trigger value="letter" class="roomy:min-h-touch">{m.rnr_tab_letter()}</Tabs.Trigger>
      </Tabs.List>
      <div class="min-h-0 min-w-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain pr-1">
        <Tabs.Content value="import">
          <ImportPanel {studio} {board} {entries} onSaid={(text: string) => (said = text)} />
        </Tabs.Content>
        <Tabs.Content value="matrix">
          <MatrixPanel {studio} {entries} onReadAgain={readBodies} />
        </Tabs.Content>
        <Tabs.Content value="letter">
          <LetterPanel {studio} {entries} onSaid={(text: string) => (said = text)} />
        </Tabs.Content>
      </div>
    </Tabs.Root>
    <p
      role="status"
      class="min-h-6 shrink-0 text-sm text-muted-foreground"
      data-testid="rnr-status"
    >
      {said}
    </p>
  </Dialog.Content>
</Dialog.Root>
