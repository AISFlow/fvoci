<!--
  The search of what cards and pages say: a field, the kind to find (all,
  cards, pages, units, and in the reader's own space diary entries), what to
  go to at once (`jumps`, drawn by who opens it), and the list of what was
  found. In the middle of the page; on a compact page it fills the screen.

  The field is a combobox and keeps the focus: the arrow keys choose a row
  of the list, Enter goes to it, ⌘/Ctrl+Enter opens it in a new tab, and
  Escape (or the back button) closes the dialog, the focus going back to
  where it was (`returnTo`). While an input method puts letters together,
  Enter and the arrows are its own. How many were found, and that a search
  is on its way or found nothing, is read out as it changes.

  Split across `SearchDialog.svelte` (lazy dialog boundary) and
  `SearchDialogBody.svelte` so the workspace shell downloads the combobox,
  hit renderer, and keyboard navigation only when search is opened.
-->
<script lang="ts" module>
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  const searchDialogBodyChunk = new LazyChunk(() => import('./SearchDialogBody.svelte'));
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';

  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';
  import type { SearchHit } from '$lib/state/content-search.ts';

  import type { SearchSession } from './search-session.svelte.ts';

  interface Props {
    open: boolean;
    session: SearchSession;
    /** The name of the board or wiki a hit is in; empty where it is not known. */
    containerOf: (hit: SearchHit) => string;
    hrefOf: (hit: SearchHit) => string;
    /** Goes to a hit in this tab. The dialog closes. */
    onGo: (hit: SearchHit) => void;
    /** Where the focus goes back to when the dialog closes without going anywhere. */
    returnTo: () => HTMLElement | undefined;
    /** The entries of diaries are a kind to find: in the reader's own space, where diaries are. */
    withEntries?: boolean;
    /** The reader's language, for the day an entry is of. */
    locale: string;
    /** What to go to at once for what is typed, above what was found. */
    jumps?: Snippet<[string]> | undefined;
  }

  let {
    open = $bindable(),
    session,
    containerOf,
    hrefOf,
    onGo,
    returnTo,
    withEntries = false,
    locale,
    jumps,
  }: Props = $props();

  let inner = $state<{ focusField: () => void; leaving: () => void }>();

  export function leaving(): void {
    inner?.leaving();
  }

  export function focusField(): void {
    inner?.focusField();
  }
</script>

<LazyDialog chunk={searchDialogBodyChunk} bind:open>
  {#snippet children(SearchDialogBody)}
    <SearchDialogBody
      bind:open
      bind:this={inner}
      {session}
      {containerOf}
      {hrefOf}
      {onGo}
      {returnTo}
      {withEntries}
      {locale}
      {jumps}
    />
  {/snippet}
</LazyDialog>
