<!--
  The frame of the workspace: the sidebar (`SidebarStrip` / `Sidebar`), the top
  bar (`TopBar`), and the pane (`children`), with dialogs in `ShellDialogs.svelte`.
  What the drawer opens over the page (the settings, the search) opens once
  the drawer has closed and given its entry of the history back.
-->
<script module lang="ts">
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  /** What the shell lends the page beside it. */
  export interface PaneTools {
    workspace: Workspace;
    /** Opens the picker of what to make; none for a guest, who makes nothing. */
    addBoard: (() => void) | undefined;
  }
</script>

<script lang="ts">
  import { onDestroy, tick, untrack, type Snippet } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { ContainerPlace } from '$lib/logic/urls.ts';
  import type { Container, ContainerKind } from '$lib/logic/wire.ts';
  import { closeOnBack, overlayOpen } from '$lib/layout/back.svelte.ts';
  import { focusRevealed, Opener } from '$lib/focus.ts';
  import { sidebarShape } from '$lib/layout/presentation.ts';
  import { paneWidths, SIDEBAR_WIDTH } from '$lib/layout/pane-widths.svelte.ts';
  import PaneResizer from '$lib/layout/PaneResizer.svelte';
  import { paneCovered, shellCovered } from '$lib/layout/over-pane.svelte.ts';
  import { page, pane } from '$lib/layout/room.svelte.ts';
  import type { Favorite } from '$lib/state/favorite-types.ts';
  import { whileHere } from '$lib/state/here.ts';
  import {
    createFromTemplate,
    type ContainerDraft,
    type NewKind,
  } from '$lib/state/new-container.ts';
  import { isGuest } from '$lib/state/people.ts';
  import type { AuditRecord } from '$lib/state/organization.ts';

  import { devReadout } from './dev.svelte.ts';
  import { DrawerHandoff } from './drawer-handoff.ts';
  import { shellLayout } from './layout.ts';
  import { makeNew } from './new-container.ts';
  import ShellDialogs from './ShellDialogs.svelte';
  import { providePeopleOpener } from './people-opener.svelte.ts';
  import { provideSearchOpener } from './search-opener.svelte.ts';
  import { togglesShortcuts } from './shortcuts-keys.ts';
  import { SidebarState } from './sidebar-state.svelte.ts';
  import Sidebar from './Sidebar.svelte';
  import type { FavoritePlaces } from './favorite-places.ts';
  import SidebarStrip from './SidebarStrip.svelte';
  import TopBar from './TopBar.svelte';
  import { undoKey } from './undo-keys.ts';

  interface Props {
    workspace: Workspace;
    initialSearch?: string | undefined;
    containerId: string | undefined;
    meTime?: boolean;
    timeHref?: string | undefined;
    onOpenTime?: (() => void) | undefined;
    todayHub?: { active: boolean; onOpen: () => void } | undefined;
    graph?: { active: boolean; onOpen: () => void } | undefined;
    reviewsToday?: boolean;
    learningToday?: boolean;
    containerHref: (container: ContainerPlace) => string;
    /** Where the reader's stars lead (`SidebarFavorites`); none, no stars in the sidebar. */
    favoritePlaces?: FavoritePlaces | undefined;
    sharedHref: (containerId: string, readToken: string) => string;
    onOpenContainer: (container: ContainerPlace) => void;
    locales?: readonly string[];
    language?: string;
    autoLocale?: string;
    onChooseLanguage?: (setting: string) => void;
    onSignOut?: () => void;
    onChangePassword?: (oldPassword: string, newPassword: string) => Promise<void>;
    accountSettings?: Snippet;
    settingsOpen?: boolean;
    shortcutsOpen?: boolean;
    orgHref?: string;
    adminHref?: string | undefined;
    onOpenOperatorAdmin?: (() => void) | undefined;
    banner?: Snippet | undefined;
    onSwitchWorkspace?: (workspaceId: string) => void;
    onCreateOrganization?: (name: string) => Promise<void>;
    readRecords?: (workspaceId: string) => Promise<AuditRecord[]>;
    search?: Snippet<[Workspace]>;
    /** Fetches ahead the page of a kind of container, of Today or of the graph. */
    onWarm?: ((page: ContainerKind | 'today' | 'graph') => void) | undefined;
    children: Snippet<[PaneTools]>;
  }

  let {
    workspace,
    initialSearch,
    containerId,
    meTime = false,
    timeHref,
    onOpenTime,
    todayHub,
    graph,
    reviewsToday = false,
    learningToday = false,
    containerHref,
    favoritePlaces,
    sharedHref,
    onOpenContainer,
    locales,
    language,
    autoLocale,
    onChooseLanguage,
    onSignOut,
    onChangePassword,
    accountSettings,
    settingsOpen = $bindable(false),
    shortcutsOpen = $bindable(false),
    orgHref,
    adminHref,
    onOpenOperatorAdmin,
    banner,
    onSwitchWorkspace,
    onCreateOrganization,
    readRecords,
    search,
    onWarm,
    children,
  }: Props = $props();

  untrack(() => {
    devReadout.start(initialSearch ?? location.search);
  });

  const sidebar = new SidebarState();
  providePeopleOpener();
  const searching = provideSearchOpener();
  const stage = $derived(page.stage);
  const layout = $derived(shellLayout(sidebarShape(stage), sidebar.collapsed));
  const drawerOut = $derived(layout.drawer && sidebar.drawerOpen);

  let shell = $state<HTMLElement | null>(null);
  let panel = $state<HTMLElement | null>(null);
  let mainPane = $state<HTMLElement | null>(null);
  let recordsOpen = $state(false);
  const worksHere = $derived(workspace.workspaces.some((one) => one.id === workspace.info?.id));

  function skipToMain(event: MouseEvent): void {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
      return;
    }
    event.preventDefault();
    focusRevealed(mainPane, { preventScroll: true });
  }

  $effect(() => {
    if (!layout.drawer) sidebar.drawerOpen = false;
  });

  closeOnBack(
    () => drawerOut,
    () => {
      sidebar.drawerOpen = false;
    },
  );

  const opener = new Opener();
  $effect(() => {
    if (!drawerOut) return;
    focusRevealed(panel, { preventScroll: true });
    return () => {
      const from = opener.take();
      const lost = document.activeElement;
      if (!from) return;
      if (lost === null || lost === document.body || panel?.contains(lost)) focusRevealed(from);
    };
  });

  function openDrawer(event: Event): void {
    handoff.cancel();
    opener.remember(event);
    sidebar.drawerOpen = true;
  }

  async function focusOn(testId: string): Promise<void> {
    await tick();
    focusRevealed(shell?.querySelector<HTMLElement>(`[data-testid="${testId}"]`));
  }

  function expand(event: Event): void {
    if (layout.drawer) {
      openDrawer(event);
    } else {
      sidebar.setCollapsed(false);
      void focusOn('close-sidebar');
    }
  }

  function closeList(): void {
    if (layout.list === 'beside') {
      sidebar.setCollapsed(true);
      void focusOn('expand-sidebar');
    } else {
      sidebar.drawerOpen = false;
    }
  }

  function openContainer(container: ContainerPlace): void {
    onOpenContainer(container);
    sidebar.drawerOpen = false;
  }

  const closeDrawerThen = (action?: () => void) =>
    action ? () => (action(), (sidebar.drawerOpen = false), undefined) : undefined;
  const drawerEntry = (entry?: { active: boolean; onOpen: () => void }) =>
    entry && {
      active: entry.active,
      onOpen: () => void (entry.onOpen(), (sidebar.drawerOpen = false)),
    };
  const todayHubEntry = $derived(drawerEntry(todayHub));
  const graphEntry = $derived(drawerEntry(graph));

  const handoff = new DrawerHandoff();
  onDestroy(() => void handoff.cancel());

  /**
   * Closes the drawer, then does `then` (`DrawerHandoff`) unless something
   * else was opened while it waited; at once where the drawer is not out.
   */
  function afterDrawerClosed(then: () => void): void {
    handoff.cancel();
    if (!drawerOut) {
      then();
      return;
    }
    handoff.start(
      () => (sidebar.drawerOpen = false),
      () => {
        if (!otherOverlayOpen()) then();
      },
    );
  }

  function openSettings(): void {
    afterDrawerClosed(() => {
      settingsOpen = true;
    });
  }

  /** From a drawer the focus goes back to what opened the drawer: the button is gone with it. */
  function openSearch(from: HTMLElement): void {
    if (drawerOut) afterDrawerClosed(() => void searching.open());
    else searching.open(from);
  }

  let picking = $state(false);
  const addBoard = (): void => {
    picking = true;
  };
  /** Makes a new board, wiki, course or diary as the window of new things asked, and opens it. */
  async function addNew(kind: NewKind, draft: ContainerDraft): Promise<void> {
    const made = await whileHere(workspace, () => makeNew(workspace, kind, draft));
    if (made) openContainer(made);
  }
  async function addFromTemplate(template: Container, draft: ContainerDraft): Promise<void> {
    const made = await whileHere(workspace, () =>
      createFromTemplate(workspace, template.id, draft),
    );
    if (made) openContainer(made);
  }

  $effect(() => {
    if (shortcutsOpen && (workspace.entered !== 'ready' || !workspace.info)) {
      shortcutsOpen = false;
    }
  });

  function otherOverlayOpen(): boolean {
    const other =
      '[aria-modal="true"]:not([data-card-dialog], [data-state="closed"]), [role="alertdialog"]:not([data-state="closed"])';
    return overlayOpen() || document.querySelector(other) !== null;
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && handoff.pending && !event.defaultPrevented) {
      event.preventDefault();
      handoff.cancel();
      return;
    }
    if (event.key === 'Escape' && drawerOut && !event.defaultPrevented) {
      if (event.target instanceof Node && panel?.contains(event.target)) {
        event.preventDefault();
        sidebar.drawerOpen = false;
      }
      return;
    }
    if (togglesShortcuts(event)) {
      if (shortcutsOpen) {
        event.preventDefault();
        shortcutsOpen = false;
        return;
      }
      if (workspace.entered === 'ready' && workspace.info && !otherOverlayOpen()) {
        event.preventDefault();
        shortcutsOpen = true;
      }
      return;
    }
    const asked = undoKey(event);
    if (!asked) return;
    event.preventDefault();
    if (asked === 'undo') void workspace.undoLast();
    else void workspace.redoLast();
  }
</script>

<svelte:window {onkeydown} />

<div
  bind:this={shell}
  data-testid="app-shell"
  data-stage={stage}
  data-sidebar={layout.list === 'beside' ? 'fixed' : drawerOut ? 'drawer' : 'closed'}
  class="flex h-[calc(100dvh-var(--safe-top))] min-h-0 overflow-hidden"
>
  <a
    href="#main-content"
    data-testid="skip-to-main"
    data-print-hide
    inert={drawerOut || paneCovered() || undefined}
    class="sr-only focus:not-sr-only focus:fixed focus:top-[calc(var(--safe-top)+0.5rem)] focus:left-[calc(var(--safe-left)+0.5rem)] focus:z-50 focus:inline-flex focus:items-center focus:rounded-md focus:border focus:border-border focus:bg-background focus:px-3 focus:py-2 focus:text-sm focus:font-medium focus:text-foreground focus:shadow-md focus:ring-2 focus:ring-ring focus:outline-none roomy:focus:min-h-touch"
    onclick={skipToMain}
  >
    {m.shell_skip_to_main()}
  </a>

  <SidebarStrip
    {workspace}
    {containerId}
    {meTime}
    {timeHref}
    onOpenTime={closeDrawerThen(onOpenTime)}
    todayHub={todayHubEntry}
    {containerHref}
    hidden={!layout.strip}
    inert={drawerOut || paneCovered()}
    onOpenContainer={openContainer}
    onExpand={expand}
    onAddBoard={addBoard}
    onOpenSettings={openSettings}
  />

  {#if drawerOut}
    <button
      type="button"
      tabindex="-1"
      data-testid="sidebar-scrim"
      data-print-hide
      aria-label={m.shell_close_sidebar()}
      class="fixed inset-0 z-40 animate-in cursor-default scrim duration-200 fade-in-0"
      onclick={() => (sidebar.drawerOpen = false)}
    ></button>
  {/if}

  <div
    bind:this={panel}
    data-testid="sidebar"
    data-print-hide
    role={drawerOut ? 'dialog' : undefined}
    aria-modal={drawerOut ? 'true' : undefined}
    aria-label={m.ui_sidebar_title()}
    tabindex="-1"
    inert={(layout.list === 'over' && !drawerOut) || shellCovered()}
    style:width={layout.list === 'beside' ? `${paneWidths.sidebar}px` : undefined}
    class={[
      'flex flex-col bg-sidebar text-sidebar-foreground outline-none',
      layout.list === 'beside'
        ? 'shrink-0 border-r'
        : 'fixed inset-y-0 left-0 z-40 w-[calc(min(18rem,75vw)+var(--safe-left))] border-r pt-(--safe-top) pl-(--safe-left) shadow-lg',
      layout.list === 'over' &&
        (drawerOut
          ? '[transition:translate_200ms_ease-out]'
          : 'invisible -translate-x-full [transition:translate_200ms_ease-in,visibility_0s_200ms]'),
    ]}
  >
    <Sidebar
      {workspace}
      {containerId}
      {meTime}
      {timeHref}
      onOpenTime={closeDrawerThen(onOpenTime)}
      todayHub={todayHubEntry}
      graph={graphEntry}
      {containerHref}
      favoritePlaces={favoritePlaces && {
        href: favoritePlaces.href,
        open: (favorite: Favorite) =>
          void (favoritePlaces.open(favorite), (sidebar.drawerOpen = false)),
      }}
      beside={layout.list === 'beside'}
      onOpenContainer={openContainer}
      onClose={closeList}
      onAddBoard={addBoard}
      onOpenSettings={openSettings}
      {orgHref}
      onOpenOperatorAdmin={closeDrawerThen(onOpenOperatorAdmin)}
      {onSwitchWorkspace}
      {onCreateOrganization}
      onOpenSearch={searching.attached ? openSearch : undefined}
      onWarmSearch={() => {
        searching.warm();
      }}
      {onWarm}
    />
  </div>

  <!-- Not while something covers the shell (the document studio): it would take the focus. -->
  {#if layout.list === 'beside' && !shellCovered()}
    <PaneResizer
      testId="sidebar-resizer"
      label={m.shell_resize_sidebar()}
      value={paneWidths.sidebar}
      min={SIDEBAR_WIDTH.min}
      max={SIDEBAR_WIDTH.max}
      onChange={(px: number) => {
        paneWidths.setSidebarWidth(px);
      }}
      onReset={() => {
        paneWidths.resetSidebarWidth();
      }}
    />
  {/if}

  <main
    bind:this={mainPane}
    id="main-content"
    class="@container/pane flex min-w-0 flex-1 flex-col outline-none"
    tabindex="-1"
    inert={drawerOut}
    {@attach pane.attach}
  >
    <TopBar
      {workspace}
      {containerId}
      {meTime}
      todayHub={todayHub?.active === true}
      {reviewsToday}
      {learningToday}
      {sharedHref}
      menuButton={layout.menuButton}
      onOpenSidebar={openDrawer}
      {search}
      onOpenShortcuts={workspace.entered === 'ready' && workspace.info
        ? () => {
            shortcutsOpen = true;
          }
        : undefined}
      inert={paneCovered()}
    />
    {#if banner}
      {@render banner()}
    {/if}
    <div class="relative min-h-0 flex-1">
      {@render children({ workspace, addBoard: isGuest(workspace) ? undefined : addBoard })}
    </div>
  </main>
</div>

<ShellDialogs
  {workspace}
  bind:picking
  bind:settingsOpen
  bind:recordsOpen
  bind:shortcutsOpen
  {worksHere}
  {locales}
  {language}
  {autoLocale}
  {onChooseLanguage}
  {onSignOut}
  {onChangePassword}
  {accountSettings}
  {adminHref}
  {onOpenOperatorAdmin}
  {containerHref}
  onOpenContainer={openContainer}
  onCreate={(kind: NewKind, draft: ContainerDraft) => void addNew(kind, draft)}
  onFromTemplate={(template: Container, draft: ContainerDraft) =>
    void addFromTemplate(template, draft)}
  {readRecords}
/>
