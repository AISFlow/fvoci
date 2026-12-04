<!--
  The search: a field, the kind to find (all, cards, pages, units, and in the
  reader's own space diary entries), and one list of the places to go to at
  once (`places`, said and drawn by who opens it) and what the search of
  bodies found. In the middle of the page; on a compact page it fills the
  screen.

  The field is a combobox and keeps the focus: the arrow keys choose a row
  of the list, from the places into what was found and around, Enter goes to
  it, ⌘/Ctrl+Enter opens it in a new tab, and Escape (or the back button)
  closes the dialog, the focus going back to where it was (`returnTo`). While an input method puts letters together,
  Enter and the arrows are its own. How many were found, and that a search
  is on its way or found nothing, is read out as it changes.

  Split across `SearchDialog.svelte` (lazy dialog boundary) and
  `SearchDialogBody.svelte` so the workspace shell downloads the combobox,
  hit renderer, and keyboard navigation only when search is opened.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';
  import type { SearchHit } from '$lib/state/content-search.ts';

  import { searchDialogBodyChunk } from './search-chunk.ts';
  import type { SearchPlace } from './search-rows.ts';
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
    /** What to go to at once for what is typed, above what was found, in their sections. */
    places?: readonly SearchPlace[];
    /** More places are being asked for (the boards of every workspace). */
    placesPending?: boolean;
    /** Draws the mark of a place. */
    placeIcon?: Snippet<[SearchPlace]> | undefined;
    /** Optional chunk override for deterministic lazy-loading tests. */
    chunk?: typeof searchDialogBodyChunk | undefined;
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
    places = [],
    placesPending = false,
    placeIcon,
    chunk = searchDialogBodyChunk,
  }: Props = $props();

  let inner = $state<{ focusField: () => void; leaving: () => void }>();

  export function leaving(): void {
    inner?.leaving();
  }

  export function focusField(): void {
    inner?.focusField();
  }
</script>

<LazyDialog {chunk} bind:open>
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
      {places}
      {placesPending}
      {placeIcon}
    />
  {/snippet}
</LazyDialog>
