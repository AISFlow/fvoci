<!--
  The sidebar: workspace switcher, the button of the search, categories with
  their containers, and footer navigation/actions (`SidebarDialogs.svelte`
  holds the dialogs). The search is the workspace's one (`onOpenSearch`):
  beside the board a bar that names its keys, in a drawer a button at its
  head, beside the one that closes it. As a drawer (a phone), its head also
  names the space the reader is in: the top bar there keeps its room for the
  title, and names no shared space. A phone's height is the list's: Today and
  the graph stand side by side, and the tools of the workspace
  (`SidebarTools`) end the list that scrolls, with only "Add", the workspaces
  and the account pinned at the foot.

  The pointer coming over a board, a wiki, a course, a trip, a diary, Today or
  the graph, or the focus coming to it, fetches its page ahead (`onWarm`).
-->
<script lang="ts">
  import LockIcon from '@lucide/svelte/icons/lock';
  import PanelLeftCloseIcon from '@lucide/svelte/icons/panel-left-close';
  import PlusIcon from '@lucide/svelte/icons/plus';
  import SearchIcon from '@lucide/svelte/icons/search';
  import SunIcon from '@lucide/svelte/icons/sun';
  import WaypointsIcon from '@lucide/svelte/icons/waypoints';
  import XIcon from '@lucide/svelte/icons/x';

  import Avatar from '$lib/components/avatar/Avatar.svelte';
  import BrandMark from '$lib/components/brand/BrandMark.svelte';
  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { shortcutKeys, shortcutLabel } from '$lib/keys.ts';
  import type { ContainerPlace } from '$lib/logic/urls.ts';
  import type { Container, ContainerKind } from '$lib/logic/wire.ts';
  import { isOwnSpace, type Category } from '$lib/state/backend.ts';
  import { firstDiary } from '$lib/state/diary.svelte.ts';
  import { whileHere } from '$lib/state/here.ts';
  import { organizationNames } from '$lib/state/organization-names.svelte.ts';
  import { isGuest, peopleOf } from '$lib/state/people.ts';
  import { containerTrash, type Trash } from '$lib/state/trash.svelte.ts';
  import { workspaceFavorites } from '$lib/state/workspace-favorites.svelte.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  import { openContainerOf } from './open-container.ts';
  import type { SidebarAsked } from './sidebar-actions.ts';
  import { PeopleOpener, peopleOpener } from './people-opener.svelte.ts';
  import SidebarDialogs from './SidebarDialogs.svelte';
  import type { FavoritePlaces } from './favorite-places.ts';
  import SidebarList from './SidebarList.svelte';
  import SidebarNavButton from './SidebarNavButton.svelte';
  import SidebarTools from './SidebarTools.svelte';
  import { spaceName } from './space-names.ts';
  import WorkspaceSwitcher from './WorkspaceSwitcher.svelte';

  interface Props {
    workspace: Workspace;
    containerId: string | undefined;
    meTime?: boolean;
    timeHref?: string | undefined;
    onOpenTime?: (() => void) | undefined;
    todayHub?: { active: boolean; onOpen: () => void } | undefined;
    /** The knowledge graph of the workspace; none of an own space. */
    graph?: { active: boolean; onOpen: () => void } | undefined;
    containerHref: (container: ContainerPlace) => string;
    /** Where the reader's stars lead; none, no stars. */
    favoritePlaces?: FavoritePlaces | undefined;
    beside: boolean;
    onOpenContainer: (container: ContainerPlace) => void;
    onClose: () => void;
    onAddBoard: () => void;
    onOpenSettings: () => void;
    orgHref?: string | undefined;
    onOpenOperatorAdmin?: (() => void) | undefined;
    onSwitchWorkspace?: ((workspaceId: string) => void) | undefined;
    onCreateOrganization?: ((name: string) => Promise<void>) | undefined;
    /** Opens the search of the workspace, from its button here; none, no button. */
    onOpenSearch?: ((from: HTMLElement) => void) | undefined;
    /** Fetches ahead what the search needs to open. */
    onWarmSearch?: (() => void) | undefined;
    /** Fetches ahead the page of a kind of container, of Today or of the graph. */
    onWarm?: ((page: ContainerKind | 'today' | 'graph') => void) | undefined;
  }

  let {
    workspace,
    containerId,
    meTime = false,
    timeHref,
    onOpenTime,
    todayHub,
    graph,
    containerHref,
    favoritePlaces,
    beside,
    onOpenContainer,
    onClose,
    onAddBoard,
    onOpenSettings,
    orgHref,
    onOpenOperatorAdmin,
    onSwitchWorkspace,
    onCreateOrganization,
    onOpenSearch,
    onWarmSearch,
    onWarm,
  }: Props = $props();

  const shown = $derived(workspace.info ?? workspace.closed);
  const ownSpace = $derived(isOwnSpace(shown));
  const orgNames = $derived(organizationNames(workspace));
  /** The space's name, as the top bar of a wide pane says it. */
  const spaceShown = $derived(
    spaceName(shown, workspace.workspaces, (orgId: string | undefined) => orgNames.of(orgId)),
  );
  const hasWorkspaceSwitcher = $derived(
    Boolean(onSwitchWorkspace && (workspace.workspaces.length > 1 || onCreateOrganization)),
  );
  $effect(() => {
    orgNames.follow(workspace.workspaces);
  });

  /**
   * Fetches ahead the page of the board, wiki, course, trip or diary (or of
   * the star) that the pointer or the focus came to in the list.
   */
  function warmFrom(event: Event): void {
    if (!onWarm || !(event.target instanceof Element)) return;
    const row = event.target.closest<HTMLElement>('[data-board], [data-favorite]');
    const { board, favorite } = row?.dataset ?? {};
    const kind = board
      ? workspace.containers.find((one) => one.id === board)?.kind
      : workspaceFavorites(workspace).list.find((one) => one.targetId === favorite)?.containerKind;
    if (kind) onWarm(kind);
  }

  const myName = $derived(
    (workspace.me && workspace.userName(workspace.me.id)) ?? m['centerPanel.unknown-user'](),
  );

  /** What the store of the container on the page says the reader may do with it. */
  const opened = $derived(openContainerOf(workspace, containerId));
  /** Today and the graph, each where the reader has it: side by side in a drawer with both. */
  const hubShown = $derived(Boolean(todayHub && workspace.me?.id));
  const graphShown = $derived(Boolean(graph && !ownSpace && workspace.me?.id));

  const firstDiaryOffered = $derived(
    ownSpace &&
      workspace.backend.diary !== undefined &&
      !workspace.containers.some((one) => one.kind === 'diary'),
  );

  async function openFirstDiary(): Promise<void> {
    const made = await whileHere(workspace, () => firstDiary(workspace));
    if (made) onOpenContainer(made);
  }

  let naming = $state.raw<{ mode: 'create' } | { mode: 'rename'; category: Category }>({
    mode: 'create',
  });
  let namingOpen = $state(false);

  function submitName(name: string): void {
    if (naming.mode === 'create') void workspace.createCategory(name);
    else if (name !== naming.category.name) void workspace.renameCategory(naming.category.id, name);
  }

  const access = $derived(peopleOf(workspace));
  /** The shell's, which other parts open too; one of its own on a sidebar alone. */
  const people = peopleOpener() ?? new PeopleOpener();
  let trashOpen = $state(false);
  let trash = $state.raw<Trash | undefined>(undefined);

  function openTrash(): void {
    trash = containerTrash(workspace);
    trashOpen = true;
    void trash.read();
  }

  let asked = $state.raw<SidebarAsked | undefined>(undefined);
  let askOpen = $state(false);
  let copyingContainer = $state.raw<Container | undefined>(undefined);
  let copyOpen = $state(false);

  async function deleteContainer(container: Container): Promise<void> {
    const here = await whileHere(workspace, async () => {
      await workspace.deleteContainer(container.id);
      return true;
    });
    if (
      !here ||
      container.id !== containerId ||
      workspace.containers.some((left) => left.id === container.id)
    ) {
      return;
    }
    const next = workspace.sidebar.flatMap((entry) => entry.containers)[0];
    if (next) onOpenContainer(next);
  }

  async function templateFromBoard(boardId: string): Promise<void> {
    const made = await whileHere(workspace, () => workspace.createTemplateFromBoard(boardId));
    if (made) onOpenContainer(made);
  }

  async function duplicateContainer(containerId: string): Promise<void> {
    const made = await whileHere(workspace, () => workspace.duplicateContainer(containerId));
    if (made) onOpenContainer(made);
  }

  function confirmed(): void {
    if (asked?.kind === 'container') void deleteContainer(asked.container);
    else if (asked?.kind === 'category') void workspace.deleteCategory(asked.category.id);
  }
</script>

<div class="flex shrink-0 items-center gap-1 px-2 pt-2 pb-1">
  <div
    data-testid="sidebar-brand"
    translate="no"
    class="flex min-w-0 flex-1 items-center gap-2 px-2 select-none"
  >
    <BrandMark class="size-6" />
    <span class="min-w-0 truncate text-lg font-semibold tracking-tight">FVOCI</span>
  </div>
  {#if onOpenSearch && !beside}
    <IconButton
      label={m.search_open()}
      data-testid="sidebar-open-search"
      aria-haspopup="dialog"
      aria-keyshortcuts={shortcutKeys('K')}
      onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) => {
        onOpenSearch(event.currentTarget);
      }}
      onpointerenter={onWarmSearch}
      onfocusin={onWarmSearch}
    >
      <SearchIcon />
    </IconButton>
  {/if}
  <IconButton
    label={beside ? m.shell_collapse_sidebar() : m.shell_close_sidebar()}
    data-testid="close-sidebar"
    onclick={onClose}
  >
    {#if beside}<PanelLeftCloseIcon />{:else}<XIcon />{/if}
  </IconButton>
</div>
{#if !beside && shown}
  <p
    class="flex min-w-0 shrink-0 items-center gap-1.5 px-4 pb-1 text-sm text-muted-foreground"
    data-testid="sidebar-space"
  >
    {#if ownSpace}<LockIcon class="size-4 shrink-0" aria-hidden="true" />{/if}
    <span class="min-w-0 truncate" title={spaceShown}>{spaceShown}</span>
  </p>
{/if}

{#if onOpenSearch && beside}
  <div class="shrink-0 px-2 py-1">
    <button
      type="button"
      data-testid="sidebar-open-search"
      aria-haspopup="dialog"
      aria-keyshortcuts={shortcutKeys('K')}
      class="flex min-h-9 w-full items-center gap-2 rounded-lg border border-input-border bg-background px-2.5 text-left text-muted-foreground hover:bg-sidebar-accent roomy:min-h-touch"
      onclick={(event) => {
        onOpenSearch(event.currentTarget);
      }}
      onpointerenter={onWarmSearch}
      onfocus={onWarmSearch}
    >
      <SearchIcon class="size-4 shrink-0" aria-hidden="true" />
      <span class="min-w-0 flex-1 truncate">{m.search_open()}</span>
      <kbd class="font-sans text-xs" aria-hidden="true">{shortcutLabel('K')}</kbd>
    </button>
  </div>
{/if}

{#snippet hub()}
  {#if todayHub}
    <SidebarNavButton
      testId="open-today-hub"
      active={todayHub.active}
      label={m.today_hub_title()}
      onclick={todayHub.onOpen}
      onWarm={() => onWarm?.('today')}
      icon={SunIcon}
    />
  {/if}
{/snippet}
{#snippet graphButton()}
  {#if graph}
    <SidebarNavButton
      testId="open-graph"
      active={graph.active}
      label={m.shell_graph()}
      onclick={graph.onOpen}
      onWarm={() => onWarm?.('graph')}
      icon={WaypointsIcon}
    />
  {/if}
{/snippet}
{#if !beside && hubShown && graphShown}
  <div class="grid shrink-0 grid-cols-2 gap-1 px-2 pb-1">
    {@render hub()}
    {@render graphButton()}
  </div>
{:else}
  {#if hubShown}<div class="shrink-0 px-2 pb-1">{@render hub()}</div>{/if}
  {#if graphShown}<div class="shrink-0 px-2 pb-1">{@render graphButton()}</div>{/if}
{/if}

{#snippet tools(part: 'diary' | 'rest' | 'drawer')}
  <SidebarTools
    {workspace}
    {part}
    {ownSpace}
    {firstDiaryOffered}
    {meTime}
    {timeHref}
    {orgHref}
    onOpenDiary={() => void openFirstDiary()}
    onOpenTrash={openTrash}
    onOpenPeople={() => {
      people.open = true;
    }}
    {onOpenTime}
    {onOpenOperatorAdmin}
  />
{/snippet}
{#snippet drawerTools()}
  {@render tools('drawer')}
{/snippet}

<nav
  class="flex min-h-0 flex-1 flex-col"
  aria-label={m.shell_boards()}
  onpointerover={warmFrom}
  onfocusin={warmFrom}
>
  <SidebarList
    {workspace}
    {containerId}
    {containerHref}
    {favoritePlaces}
    canDeleteOpenContainer={opened.canDelete}
    openContainerJoinable={opened.joinable}
    footer={beside ? undefined : drawerTools}
    {onOpenContainer}
    onNewCategory={() => {
      naming = { mode: 'create' };
      namingOpen = true;
    }}
    onRenameCategory={(category: Category) => {
      naming = { mode: 'rename', category };
      namingOpen = true;
    }}
    onDeleteCategory={(category: Category) => {
      asked = { kind: 'category', category };
      askOpen = true;
    }}
    onTemplateFromBoard={(id: string) => void templateFromBoard(id)}
    onDuplicateContainer={(id: string) => void duplicateContainer(id)}
    onCopyToWorkspace={(container: Container) => {
      copyingContainer = container;
      copyOpen = true;
    }}
    onDeleteContainer={(container: Container) => {
      asked = { kind: 'container', container };
      askOpen = true;
    }}
  />
</nav>

<div class="shrink-0 border-t p-2 pb-[calc(0.5rem+var(--safe-bottom))]">
  {#if beside}{@render tools('diary')}{/if}
  {#if workspace.info && !isGuest(workspace)}
    <button
      type="button"
      data-testid="add-board"
      class="flex min-h-8 w-full items-center gap-2 rounded-md px-2 text-left hover:bg-sidebar-accent roomy:min-h-touch"
      onclick={onAddBoard}
    >
      <PlusIcon class="size-5 shrink-0 p-0.5" aria-hidden="true" />
      <span class="min-w-0 flex-1 truncate">{m.shell_add_board()}</span>
    </button>
  {/if}
  {#if beside}{@render tools('rest')}{/if}
  {#if hasWorkspaceSwitcher && onSwitchWorkspace}
    <div class="mt-1 border-t pt-1 first:mt-0 first:border-t-0 first:pt-0">
      <WorkspaceSwitcher
        workspaces={workspace.workspaces}
        current={shown?.id}
        orgName={(orgId: string | undefined) => orgNames.of(orgId)}
        onSwitch={onSwitchWorkspace}
        {onCreateOrganization}
      />
    </div>
  {/if}
  <button
    type="button"
    data-testid="open-settings"
    aria-label={m.shell_account_of({ name: myName })}
    aria-haspopup="dialog"
    class="flex min-h-8 w-full items-center gap-2 rounded-md px-2 text-left hover:bg-sidebar-accent roomy:min-h-touch"
    onclick={onOpenSettings}
  >
    <Avatar
      name={myName}
      colorKey={workspace.me?.id}
      locale={workspace.locale}
      decorative
      class="size-5"
    />
    <span class="min-w-0 flex-1 truncate">{myName}</span>
  </button>
</div>

<SidebarDialogs
  {workspace}
  {access}
  bind:peopleOpen={people.open}
  {trash}
  bind:trashOpen
  {naming}
  bind:namingOpen
  onSubmitName={submitName}
  {asked}
  bind:askOpen
  onConfirmDelete={confirmed}
  {copyingContainer}
  bind:copyOpen
  onCopiedToWorkspace={onOpenContainer}
/>
