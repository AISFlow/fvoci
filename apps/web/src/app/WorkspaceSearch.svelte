<!--
  The search of the workspace, where the features meet: its button (in the
  top bar), the sidebar's (`searchOpener`), its keys (⌘K on Apple's devices,
  Ctrl+K elsewhere), its dialog, and going by the router to what it found.

  One list: the places to go to at once (`searchPlaces`): the reader's stars
  and, before anything is typed, what they opened last on this browser
  (`recent-places.ts`, at most eight, never of a diary); the boards, wikis,
  courses, trips and diaries whose title holds what is typed; and the boards
  of every workspace the backend finds for it (`BoardSearch`, none for a
  guest). Then, where the server says it searches bodies (`searchEnabled`,
  which every server does: on its search server, or on its database), the
  cards, pages, units and, in the reader's own space, the diary entries that
  say it; a search server that does not answer, or cannot hold its index,
  answers each search 503, which the dialog says. Where bodies are not
  searched, or until that is known, the search still opens and goes to places
  by their titles: the sidebar has no search of its own.

  `#12` finds `#12` cards across every readable board in the workspace, and
  where a board is shown, that board's card (`#12`, `12`) comes first
  (`numbered-search.ts`). A card opens over the view of its board that is
  shown, or else over the board's first view; a page at its wiki's address
  (`places.ts`). The name of the board or wiki of a hit is the one the
  sidebar knows, or else the title the search returned.
-->
<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';

  import SearchIcon from '@lucide/svelte/icons/search';

  import type { LazyChunk } from '$lib/chunk-reload.svelte.ts';
  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import {
    opensSearch,
    searchKeysLabel,
    searchKeysNames,
  } from '$lib/features/search/search-keys.ts';
  import { BoardSearch } from '$lib/features/search/board-search.svelte.ts';
  import { findNumbered, type NumberedSearch } from '$lib/features/search/numbered-search.ts';
  import type { SearchPlace } from '$lib/features/search/search-rows.ts';
  import { SearchSession } from '$lib/features/search/search-session.svelte.ts';
  import { SearchSwitch } from '$lib/features/search/search-switch.svelte.ts';
  import { searchDialogBodyChunk } from '$lib/features/search/search-chunk.ts';
  import SearchDialog from '$lib/features/search/SearchDialog.svelte';
  import FavoriteIcon from '$lib/features/shell/FavoriteIcon.svelte';
  import { searchOpener } from '$lib/features/shell/search-opener.svelte.ts';
  import { shownTitle } from '$lib/features/shell/shown-title.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { overlayOpen } from '$lib/layout/back.svelte.ts';
  import { Opener } from '$lib/focus.ts';
  import type { Container } from '$lib/logic/wire.ts';
  import { isOwnSpace } from '$lib/state/backend.ts';
  import type { Favorite } from '$lib/state/favorite-types.ts';
  import { isGuest } from '$lib/state/people.ts';
  import { isOpen } from '$lib/state/workspace-entry.ts';
  import { workspaceFavorites } from '$lib/state/workspace-favorites.svelte.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import type { SearchHit } from '$lib/state/content-search.ts';

  import { focusThePlace, goToPlace, placeOfFavorite, routeOfPlace, type Place } from './places.ts';
  import { warmPage } from './preload.ts';
  import { shownRecents } from './recent-places.ts';
  import { placeRoute } from './route-path.ts';
  import type { Router } from './router.svelte.ts';
  import { searchPlaces } from './search-places.ts';

  interface Props {
    workspace: Workspace;
    router: Router;
    /** Optional chunk override for intent-prefetch tests. */
    dialogChunk?: Pick<LazyChunk<unknown>, 'load'> | undefined;
  }

  let { workspace, router, dialogChunk = searchDialogBodyChunk }: Props = $props();

  let open = $state(false);
  let session = $state.raw<SearchSession | undefined>(undefined);
  let searchedWorkspaceId: string | undefined;
  let dialog = $state<{ focusField: () => void; leaving: () => void }>();
  const opener = new Opener();

  /** Asked of each backend the workspace has (one, for the life of the page). */
  const enabled = $derived(new SearchSwitch(workspace.backend.search));
  // The server says it searches bodies after the search was opened and typed in: asked for now.
  // Only the switch is followed: what is typed afterwards waits for its pause as ever.
  $effect(() => {
    if (enabled.on) untrack(() => session?.searchable());
  });

  const keys = searchKeysLabel();

  const favorites = $derived(workspaceFavorites(workspace));
  /** What the reader opened last here, read each time the search opens. */
  let recents = $state.raw<readonly Favorite[]>([]);
  /** Which opening of the search the places read last are of: an earlier one's are not shown. */
  let recentsTurn = 0;

  /**
   * The boards of every workspace whose title has what is typed: a guest's are
   * their own alone, and none of a workspace locked while they were asked for.
   */
  const boards = new BoardSearch(async (text) =>
    isGuest(workspace)
      ? []
      : (await workspace.searchBoards(text)).filter((board) =>
          workspace.workspaces.some((one) => one.id === board.workspaceId && isOpen(one)),
        ),
  );
  // Nothing of an opening outlives the search: no pause, wait or answer still on its way.
  onDestroy(endSession);

  /** Where the sidebar opens it from. */
  const shell = searchOpener();
  $effect(() => shell?.attach({ open: openSearch, warm: warmSearch }));

  /** The places for what is typed, where all kinds are found. */
  const places = $derived<SearchPlace[]>(
    session && open && session.kind === undefined
      ? searchPlaces(
          workspace,
          {
            query: session.query,
            favorites: favorites.list,
            recents,
            found: boards.found,
          },
          {
            favoriteHref,
            goToFavorite: (place: Favorite) => void goToFavorite(place),
            containerHref: (container: Container) => router.href(placeRoute(container)),
            jump: (container: Container) => void jump(container),
            warm: ({ kind }) => {
              warmPage(kind);
            },
          },
        )
      : [],
  );

  /** Nothing more is asked or shown of this opening. */
  function endSession(): void {
    session?.close();
    boards.stop();
  }

  // Drops open search hits (including personal diary entries) when the workspace locks or switches.
  $effect(() => {
    if (!session && !open) return;
    if (workspace.entered !== 'ready' || workspace.info?.id !== searchedWorkspaceId) {
      endSession();
      session = undefined;
      recents = [];
      recentsTurn += 1;
      open = false;
    }
  });

  /** Where the focus goes back to: where it was, or the page where that is gone. */
  function returnTo(): HTMLElement | undefined {
    return opener.take() ?? document.querySelector('main') ?? undefined;
  }

  /** Asks for the hits of the words in the field: where the server searches bodies. */
  function contentSearch(workspaceId: string): SearchSession {
    const { backend } = workspace;
    const search: NumberedSearch = {
      find: (ask) => backend.search.find(workspaceId, ask),
      numbered: (boardId, number) => backend.references.numbered(workspaceId, boardId, number),
      boardShown: () => (router.route.kind === 'board' ? router.route.boardId : undefined),
    };
    return new SearchSession({
      find: (ask) => findNumbered(search, ask),
      searches: () => enabled.on,
      onRefused: (error) => {
        workspace.report('load', error);
      },
      onType: (query) => {
        // A guest has no boards of other workspaces: nothing is asked, nothing waits.
        if (!isGuest(workspace)) boards.run(query);
      },
    });
  }

  /**
   * Opens the search, from `from` (the button pressed); whether it did. Never
   * over another overlay: the wiki's drawer of pages leaves the top bar out of
   * its reach, and going from the search to a page of the same wiki would
   * leave it open, without its entry of the history.
   */
  function openSearch(from?: HTMLElement): boolean {
    const workspaceId = workspace.info?.id;
    if (workspace.entered !== 'ready' || !workspaceId || otherOverlayOpen()) return false;
    const focused = document.activeElement;
    // Not the field of the search that was just closed and is fading out: it goes.
    const kept = focused instanceof HTMLElement && !focused.closest('[data-search-dialog]');
    opener.hold(from ?? (kept ? focused : undefined));
    endSession();
    searchedWorkspaceId = workspaceId;
    session = contentSearch(workspaceId);
    open = true;
    void favorites.read();
    recents = [];
    const turn = ++recentsTurn;
    void shownRecents(workspace).then((shown) => {
      // Not those of an opening before, nor of the workspace left meanwhile.
      if (open && turn === recentsTurn && workspace.info?.id === workspaceId) recents = shown;
    });
    return true;
  }

  /**
   * Whether a drawer, a sheet or a dialog other than a card's is open: all are
   * modal (`aria-modal`), and those the back button closes say so too. A
   * dialog closed and still fading out (the search's own, after a hit was
   * chosen) is none.
   */
  function otherOverlayOpen(): boolean {
    const other = '[aria-modal="true"]:not([data-card-dialog], [data-state="closed"])';
    return overlayOpen() || document.querySelector(other) !== null;
  }

  /**
   * ⌘K, or Ctrl+K off Apple's devices. Open, they go back to the field (held down, they do
   * nothing more). Over a drawer, a sheet or another dialog they open
   * nothing: going somewhere from the search would leave that open over the
   * new page, and its entry of the history with it. A card is no such thing:
   * the search opens over it.
   */
  function onkeydown(event: KeyboardEvent): void {
    if (!opensSearch(event)) return;
    if (open) {
      event.preventDefault();
      if (!event.repeat) dialog?.focusField();
      return;
    }
    if (!event.repeat && openSearch()) event.preventDefault();
  }

  /** A hit, in the workspace shown. */
  function placeOf(hit: SearchHit): Place {
    return { ...hit, workspaceId: workspace.info?.id };
  }

  function hrefOf(hit: SearchHit): string {
    return router.href(routeOfPlace(router, placeOf(hit)));
  }

  /**
   * Closes the search, then goes (`going`), once the dialog has given its
   * entry of the history back: the history is then as if the place was
   * opened from the page.
   */
  async function leave(going: () => void): Promise<void> {
    endSession();
    open = false;
    await tick();
    going();
    await tick();
    settleFocus();
  }

  /** Goes to a hit (`goToPlace`). */
  function go(hit: SearchHit): Promise<void> {
    const place = placeOf(hit);
    return leave(() => {
      goToPlace(router, place);
    });
  }

  /**
   * After going: the focus, still in the field fading out (and then on
   * nothing), goes to the card shown, else to the page. A card that opens
   * later, over another board, takes it from there.
   */
  function settleFocus(): void {
    const at = document.activeElement;
    if (at instanceof HTMLElement && at !== document.body && !at.closest('[data-search-dialog]')) {
      return;
    }
    focusThePlace();
  }

  /** Opens a board, a wiki, a course, a trip or a diary, of this workspace or another, as from the sidebar. */
  function jump(container: Container): Promise<void> {
    return leave(() => {
      router.openContainer(container);
    });
  }

  function favoriteHref(place: Favorite): string {
    return router.href(routeOfPlace(router, placeOfFavorite(place, workspace.info?.id)));
  }

  /** Goes to a star or to what was opened last, as to a hit. */
  function goToFavorite(place: Favorite): Promise<void> {
    const workspaceId = workspace.info?.id;
    return leave(() => {
      goToPlace(router, placeOfFavorite(place, workspaceId));
    });
  }

  function containerOf(hit: SearchHit): string {
    const container = workspace.containers.find((one) => one.id === hit.containerId);
    if (container) return shownTitle(container);
    if (hit.containerTitle !== undefined) {
      return shownTitle({ title: hit.containerTitle, kind: hit.containerKind });
    }
    return '';
  }

  function warmSearch(): void {
    if (workspace.entered !== 'ready' || !workspace.info?.id) return;
    dialogChunk.load();
  }
</script>

<svelte:window {onkeydown} />

{#snippet placeIcon(place: SearchPlace)}
  <FavoriteIcon
    kind={place.mark.kind}
    icon={place.mark.icon}
    title={place.title}
    containerKind={place.mark.containerKind}
    locale={workspace.locale}
  />
{/snippet}

<IconButton
  label={m.search_open()}
  title={m.search_open_keys({ keys })}
  data-testid="open-search"
  aria-haspopup="dialog"
  aria-keyshortcuts={searchKeysNames()}
  onpointerenter={warmSearch}
  onfocusin={warmSearch}
  onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) => {
    openSearch(event.currentTarget);
  }}
>
  <SearchIcon />
</IconButton>

{#if session}
  <SearchDialog
    bind:open={
      () => open,
      (next: boolean) => {
        open = next;
        if (!next) endSession();
      }
    }
    {session}
    {containerOf}
    {hrefOf}
    bind:this={dialog}
    onGo={(hit: SearchHit) => void go(hit)}
    {returnTo}
    withEntries={isOwnSpace(workspace.info)}
    locale={workspace.locale}
    {places}
    placesPending={boards.pending && session.kind === undefined}
    {placeIcon}
  />
{/if}
