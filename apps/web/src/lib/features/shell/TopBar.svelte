<!--
  The top row of the pane: which space this is in (`SpaceBadge`), the active
  board, wiki, course, diary, or personal/today screen, container description
  popover (`ContainerDescription`), container tools (`TopBarContainerTools`),
  search/notifications, and undo/redo (folded into `bar-menu` on narrow panes).
-->
<script lang="ts">
  import CalendarCheckIcon from '@lucide/svelte/icons/calendar-check';
  import ClockIcon from '@lucide/svelte/icons/clock';
  import EllipsisIcon from '@lucide/svelte/icons/ellipsis';
  import MenuIcon from '@lucide/svelte/icons/menu';
  import Redo2Icon from '@lucide/svelte/icons/redo-2';
  import SunIcon from '@lucide/svelte/icons/sun';
  import Undo2Icon from '@lucide/svelte/icons/undo-2';
  import type { Snippet } from 'svelte';

  import { favoriteAction } from '$lib/components/favorite-toggle/favorite-action.ts';
  import FavoriteToggle from '$lib/components/favorite-toggle/FavoriteToggle.svelte';
  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';
  import ActionMenu from '$lib/components/menu/ActionMenu.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { shortcutKeys, shortcutLabel } from '$lib/keys.ts';
  import { cardTrash, type Trash } from '$lib/state/trash.svelte.ts';
  import { workspaceFavorites } from '$lib/state/workspace-favorites.svelte.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  import BoardTitle from './BoardTitle.svelte';
  import { buildTopBarNarrowActions, containerBarToolsOf } from './container-bar-tools.svelte.ts';
  import ContainerDescription from './ContainerDescription.svelte';
  import ContainerIcon from './ContainerIcon.svelte';
  import { shareDialogChunk, trashDialogChunk } from './dialog-chunks.ts';
  import { namedAs, shownTitle } from './shown-title.ts';
  import SpaceBadge from './SpaceBadge.svelte';
  import TopBarContainerTools from './TopBarContainerTools.svelte';

  interface Props {
    workspace: Workspace;
    /** The board, wiki, course, or diary on the page. */
    containerId: string | undefined;
    /** Whether the personal "My time" screen is shown. */
    meTime?: boolean;
    /** Whether the unified account "Today" hub is shown. */
    todayHub?: boolean;
    /** Whether the workspace "Today's reviews" screen is shown. */
    reviewsToday?: boolean;
    /** Whether the workspace "Today's learning" screen is shown. */
    learningToday?: boolean;
    /** The address of a board's or a wiki's public link with its read token. */
    sharedHref: (containerId: string, readToken: string) => string;
    /** Show the button that opens the drawer. */
    menuButton: boolean;
    onOpenSidebar: (event: MouseEvent) => void;
    /** The buttons of the search and of the notifications, where there are any. */
    search?: Snippet<[Workspace]>;
    /** Opens the keyboard shortcuts dialog from narrow `bar-menu`. */
    onOpenShortcuts?: (() => void) | undefined;
    /** Kept away: a drawer of the screen below is out. */
    inert?: boolean;
  }

  let {
    workspace,
    containerId,
    meTime = false,
    todayHub = false,
    reviewsToday = false,
    learningToday = false,
    sharedHref,
    menuButton,
    onOpenSidebar,
    search,
    onOpenShortcuts,
    inert = false,
  }: Props = $props();

  let sharing = $state(false);
  /** The sharing dialog was opened from the number of members: it begins at them. */
  let sharingMembers = $state(false);
  let trashOpen = $state(false);
  /** The container whose description is open (`ContainerDescription`): another starts closed. */
  let describingIn = $state<string | undefined>(undefined);
  /** The deleted cards of the board, read anew each time they are shown. */
  let trash = $state.raw<Trash | undefined>(undefined);

  /** The container as the workspace list has it: known before the container itself is read. */
  const listed = $derived(workspace.containers.find((candidate) => candidate.id === containerId));
  /** The open board, once it is read: who is on it and what the reader may do. */
  const store = $derived(
    workspace.board?.boardId === containerId && workspace.board?.status === 'ready'
      ? workspace.board
      : undefined,
  );
  /** The open wiki, where the page is one: its admins change its description. */
  const wiki = $derived.by(() => {
    const active = workspace.activeContainer;
    return active?.kind === 'wiki' && active.wikiId === containerId ? active : undefined;
  });
  /** The open course, where the page is one: its admins change its description. */
  const course = $derived.by(() => {
    const active = workspace.activeContainer;
    return active?.kind === 'course' && active.courseId === containerId ? active : undefined;
  });
  /** The open diary, where the page is one. */
  const diary = $derived.by(() => {
    const active = workspace.activeContainer;
    return active?.kind === 'diary' && active.diaryId === containerId ? active : undefined;
  });
  /** The open trip, where the page is one. */
  const trip = $derived.by(() => {
    const active = workspace.activeContainer;
    return active?.kind === 'trip' && active.tripId === containerId ? active : undefined;
  });
  /** The container as it is read where it is open, else as the list has it. */
  const container = $derived(
    store?.board ?? wiki?.wiki ?? course?.course ?? diary?.diary ?? trip?.trip ?? listed,
  );
  /** Whether an open wiki already renders its own `<h1>` (an open page or its not-found screen). */
  const wikiHasHeading = $derived(
    wiki?.openPage !== undefined &&
      (wiki.openPage.missing ||
        wiki.page(wiki.openPage.pageId) !== undefined ||
        wiki.openPage.meta !== undefined),
  );
  /** Whether the page renders its own `<h1>`: an open wiki's, or a trip's as it is read (`TripScreen`). */
  const pageHasHeading = $derived(wikiHasHeading || trip?.trip !== undefined);
  /** Sharing is for the board's admins; a template is shared as it is made, never joined. */
  const canShare = $derived(store?.canShare === true && store.board?.isTemplate !== true);
  /** The trash of cards is for the board's editors, as the server has it. */
  const canRestoreCards = $derived(store?.canEdit === true);
  /** Registered container tools for an open wiki, course, or diary. */
  const containerTools = $derived(containerBarToolsOf(workspace, containerId));

  /** Changes the description, for whoever may: a board's editors, a wiki's or course's admins. */
  const describe = $derived.by(() => {
    if (store?.canEdit) {
      const board = store;
      return (description: string) =>
        void board.changeBoard(
          (current) => ({ ...current, description }),
          'changeBoardDescription',
        );
    }
    if (wiki?.canManage) {
      const open = wiki;
      return (description: string) => void open.changeWiki({ description });
    }
    if (course?.canManage) {
      const open = course;
      return (description: string) => void open.changeCourse({ description });
    }
    return undefined;
  });

  const stars = $derived(workspaceFavorites(workspace));
  /** Whether the container takes a star: a diary and a template take none. */
  const starrable = $derived(
    container !== undefined && container.kind !== 'diary' && !container.isTemplate,
  );
  /** The star's line of the narrow pane's menu, once the stars are read. */
  const starLine = $derived(
    starrable && container ? favoriteAction(stars, container.id) : undefined,
  );

  function openTrash(): void {
    if (!store) return;
    trash = cardTrash(store);
    trashOpen = true;
    void trash.read();
  }

  function openShareBoard(): void {
    sharingMembers = false;
    sharing = true;
  }

  function openBoardMembers(): void {
    sharingMembers = true;
    sharing = true;
  }

  const narrowActions = $derived(
    buildTopBarNarrowActions({
      workspace,
      starLine,
      descriptionLabel:
        container?.description || describe
          ? container?.description
            ? m.shell_description()
            : m.shell_description_add()
          : undefined,
      onDescribe: () => {
        describingIn = containerId;
      },
      canShareBoard: canShare,
      onShareBoard: openShareBoard,
      canRestoreCards,
      onOpenCardTrash: openTrash,
      containerTools,
      onOpenShortcuts,
    }),
  );
</script>

<header
  data-testid="top-bar"
  data-print-hide
  {inert}
  class="flex h-12 shrink-0 items-center gap-1 border-b px-1.5 @columns/pane:h-14 @columns/pane:gap-2 @columns/pane:px-3"
>
  {#if menuButton}
    <IconButton label={m.shell_open_sidebar()} data-testid="open-sidebar" onclick={onOpenSidebar}>
      <MenuIcon />
    </IconButton>
  {/if}

  <SpaceBadge {workspace} />

  {#if meTime}
    <div class="flex min-w-0 shrink items-center gap-2 pl-1">
      <ClockIcon class="size-5 shrink-0 text-muted-foreground" aria-hidden="true" />
      <h1
        class="min-w-0 truncate text-base font-semibold @columns/pane:text-lg"
        data-testid="top-bar-time-title"
      >
        {m.time_title()}
      </h1>
    </div>
  {:else if reviewsToday}
    <div class="flex min-w-0 shrink items-center gap-2 pl-1">
      <CalendarCheckIcon class="size-5 shrink-0 text-muted-foreground" aria-hidden="true" />
      <h1
        class="min-w-0 truncate text-base font-semibold @columns/pane:text-lg"
        data-testid="top-bar-reviews-title"
      >
        {m.today_reviews_title()}
      </h1>
    </div>
  {:else if learningToday}
    <div class="flex min-w-0 shrink items-center gap-2 pl-1">
      <CalendarCheckIcon class="size-5 shrink-0 text-muted-foreground" aria-hidden="true" />
      <h1
        class="min-w-0 truncate text-base font-semibold @columns/pane:text-lg"
        data-testid="top-bar-learning-today-title"
      >
        {m.learning_today_title()}
      </h1>
    </div>
  {:else if todayHub}
    <div class="flex min-w-0 shrink items-center gap-2 pl-1">
      <SunIcon class="size-5 shrink-0 text-muted-foreground" aria-hidden="true" />
      <h1
        class="min-w-0 truncate text-base font-semibold @columns/pane:text-lg"
        data-testid="top-bar-today-hub-title"
      >
        {m.today_hub_title()}
      </h1>
    </div>
  {:else if container}
    <div class="flex min-w-0 shrink items-center gap-1.5 pl-1">
      <ContainerIcon
        icon={container.icon}
        kind={container.kind}
        title={container.title}
        locale={workspace.locale}
      />
      {#if pageHasHeading}
        <span class="flex min-w-0 shrink text-base font-semibold @columns/pane:text-lg">
          <span data-testid="board-title-text" class="min-w-0 truncate px-1.5">
            {shownTitle(container)}
          </span>
        </span>
      {:else}
        <h1
          class="flex min-w-0 shrink text-base font-semibold @columns/pane:text-lg"
          aria-label={namedAs(container.kind, shownTitle(container))}
        >
          {#if store?.canEdit}
            {#key container.id}
              <BoardTitle
                title={container.title}
                onChange={(title: string) =>
                  void store.changeBoard((current) => ({ ...current, title }), 'changeBoardTitle')}
              />
            {/key}
          {:else}
            <span data-testid="board-title-text" class="min-w-0 truncate px-1.5">
              {shownTitle(container)}
            </span>
          {/if}
        </h1>
      {/if}
      {#if starrable}
        <span class="hidden shrink-0 @view-row/pane:flex">
          <FavoriteToggle {stars} targetId={container.id} />
        </span>
      {/if}
    </div>
    {#if container.description || describe}
      {#key container.id}
        <ContainerDescription
          bind:open={
            () => describingIn === container.id,
            (open: boolean) => {
              describingIn = open ? container.id : undefined;
            }
          }
          description={container.description}
          onChange={describe}
        />
      {/key}
    {/if}
    {#if container.isTemplate}
      <span
        data-testid="template-note"
        title={m['Workspace.editing-board-template']()}
        class="shrink-0 rounded-md border border-dashed px-1.5 py-0.5 text-xs text-muted-foreground"
      >
        <span aria-hidden="true">{m.shell_template_note()}</span>
        <span class="sr-only">{m['Workspace.editing-board-template']()}</span>
      </span>
    {/if}
    {#if store && !store.canEdit}
      <span
        data-testid="read-only"
        class="shrink-0 rounded-md border px-1.5 py-0.5 text-xs text-muted-foreground"
      >
        {m.shared_read_only()}
      </span>
    {/if}
  {/if}

  <div class="min-w-0 flex-1"></div>

  <TopBarContainerTools
    {workspace}
    {store}
    canShareBoard={canShare}
    {canRestoreCards}
    onOpenMembers={openBoardMembers}
    onShareBoard={openShareBoard}
    onOpenCardTrash={openTrash}
    tools={containerTools}
  />

  {@render search?.(workspace)}

  <!-- An undo or redo waiting for a write says so on both (on the menu in a narrow pane), until it is carried out. -->
  <IconButton
    label={m['UndoRedoHotKeys.canUndo']()}
    data-testid="undo"
    title={m['UndoRedoHotKeys.canUndo']() + ' (' + shortcutLabel('Z') + ')'}
    aria-keyshortcuts={shortcutKeys('Z')}
    disabled={!workspace.canUndo}
    aria-busy={workspace.undoBusy}
    class="aria-busy:motion-safe:animate-pulse aria-busy:motion-reduce:opacity-60 @max-columns/pane:hidden"
    onclick={() => void workspace.undoLast()}
  >
    <Undo2Icon />
  </IconButton>
  <IconButton
    label={m['UndoRedoHotKeys.canRedo']()}
    data-testid="redo"
    title={m['UndoRedoHotKeys.canRedo']() + ' (' + shortcutLabel('Z', { shift: true }) + ')'}
    aria-keyshortcuts={shortcutKeys('Z', { shift: true })}
    disabled={!workspace.canRedo}
    aria-busy={workspace.undoBusy}
    class="aria-busy:motion-safe:animate-pulse aria-busy:motion-reduce:opacity-60 @max-columns/pane:hidden"
    onclick={() => void workspace.redoLast()}
  >
    <Redo2Icon />
  </IconButton>
  <ActionMenu title={m.shell_bar_more()} actions={narrowActions}>
    {#snippet trigger(props: Record<string, unknown>)}
      <IconButton
        {...props}
        label={m.shell_bar_more()}
        data-testid="bar-menu"
        aria-busy={workspace.undoBusy}
        class="aria-busy:motion-safe:animate-pulse aria-busy:motion-reduce:opacity-60 @columns/pane:hidden"
      >
        <EllipsisIcon />
      </IconButton>
    {/snippet}
  </ActionMenu>
</header>

{#if store && canRestoreCards}
  <LazyDialog chunk={trashDialogChunk} bind:open={trashOpen}>
    {#snippet children(TrashDialog)}
      <TrashDialog
        bind:open={trashOpen}
        {trash}
        {workspace}
        title={m.shell_trash_cards()}
        description={m.shell_trash_cards_retention({ days: workspace.trashRetentionDays })}
        untitled={m['KanbanCard.untitled']()}
        testId="card-trash"
      />
    {/snippet}
  </LazyDialog>
{/if}

<!-- Whoever reads the board may see its members; only its admins change them or share it. -->
{#if store?.board}
  {@const openStore = store}
  <LazyDialog chunk={shareDialogChunk} bind:open={sharing}>
    {#snippet children(ShareDialog)}
      <ShareDialog
        bind:open={sharing}
        {workspace}
        shareable={openStore}
        membersOnly={!canShare}
        readOnly={!canShare}
        at={sharingMembers ? 'members' : undefined}
        linkOf={(readToken: string) =>
          new URL(sharedHref(openStore.boardId, readToken), location.href).href}
      />
    {/snippet}
  </LazyDialog>
{/if}
