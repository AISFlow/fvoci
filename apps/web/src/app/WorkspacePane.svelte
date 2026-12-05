<!--
  What the pane of the workspace shows, by the address: the board, wiki,
  course, diary, or personal/learning screen it names, SSO/password lock gates,
  or not-found/loading states; and, for the bodies shown in it, what draws
  their board views (BoardViewHost.svelte).
-->
<script lang="ts" module>
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  const wikiPageChunk = new LazyChunk(() => import('./WikiPage.svelte'));
  const coursePageChunk = new LazyChunk(() => import('./CoursePage.svelte'));
  const diaryPageChunk = new LazyChunk(() => import('./DiaryPage.svelte'));
  const myTimePageChunk = new LazyChunk(() => import('./MyTimePage.svelte'));
  const todayHubChunk = new LazyChunk(() => import('./TodayHubPage.svelte'));
  const tripPageChunk = new LazyChunk(() => import('./TripPage.svelte'));
  const studioPageChunk = new LazyChunk(() => import('./DocumentStudioPage.svelte'));
  const graphPageChunk = new LazyChunk(() => import('./GraphPage.svelte'));
</script>

<script lang="ts">
  import { untrack } from 'svelte';

  import OwnSpaceLocked from '$lib/features/account/OwnSpaceLocked.svelte';
  import SignInNotice from '$lib/features/account/SignInNotice.svelte';
  import SsoRequired from '$lib/features/account/SsoRequired.svelte';
  import { nameOfWorkspace } from '$lib/components/workspace-name.ts';
  import { invitesPeople, peopleOpener } from '$lib/features/shell/people-opener.svelte.ts';
  import WorkspaceStart from '$lib/features/shell/WorkspaceStart.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { confirmPassword } from '$lib/state/account.ts';
  import { isOwnSpace, type WorkspaceInfo } from '$lib/state/backend.ts';
  import { newKinds } from '$lib/state/new-container.ts';
  import { followDeviceTimeZone } from '$lib/state/time-zone-sync.svelte.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';

  import BoardViewHost from './embedded/BoardViewHost.svelte';
  import { lastPlace, rememberPlace, TODAY_PLACE } from './last-workspace.ts';
  import { recentOfRoute, rememberRecent } from './recent-places.ts';
  import LazyView from './LazyView.svelte';
  import NotFound from './NotFound.svelte';
  import { boardPageChunk } from './page-chunks.ts';
  import {
    cardIdOf,
    placeRoute,
    shownContainerId,
    workspaceIdOf,
    type Router,
  } from './router.svelte.ts';

  interface Props {
    workspace: Workspace;
    router: Router;
    refused: string | null;
    onGoOn: () => void;
    onOpenLinked: () => void;
    openWorkspaces: readonly (WorkspaceInfo & { href: string })[];
    onSso: (orgId: string) => Promise<void>;
    onAddBoard?: (() => void) | undefined;
    onOpenSettings?: (() => void) | undefined;
  }

  let {
    workspace,
    router,
    refused,
    onGoOn,
    onOpenLinked,
    openWorkspaces,
    onSso,
    onAddBoard,
    onOpenSettings,
  }: Props = $props();

  /** The shell's opener of the people dialog, which an empty workspace offers its administrator. */
  const people = peopleOpener();
  const routeWorkspaceId = $derived(workspaceIdOf(router.route));
  const shown = $derived(
    workspace.entered === 'ready' && workspace.info?.id === routeWorkspaceId
      ? workspace.info
      : undefined,
  );
  const here = $derived(workspace.asked === routeWorkspaceId);
  const placeId = $derived(shownContainerId(router.route));
  const showingTodayHub = $derived(
    router.route.kind === 'todayHub' ||
      ((router.route.kind === 'learningToday' || router.route.kind === 'reviewsToday') &&
        shown !== undefined &&
        Boolean(workspace.backend.course)),
  );

  const processingSuspended = $derived(Boolean(workspace.me?.processingSuspendedAt));

  // Fetch `BoardPage` as soon as the route targets a board, without waiting for `shown`.
  $effect.pre(() => {
    if (!processingSuspended && router.route.kind === 'board') {
      untrack(() => {
        boardPageChunk.ensure();
      });
    }
  });

  // Close any open routed card dialog if processing becomes suspended live.
  $effect(() => {
    if (!processingSuspended) return;
    if (cardIdOf(router.route) !== undefined) {
      untrack(() => {
        router.closeCard();
      });
    }
  });

  // Without a container or learning screen in the address: the last place in this workspace, or the first.
  $effect(() => {
    if (!shown || router.route.kind !== 'workspace') return;
    const listed = workspace.sidebar.flatMap((entry) => entry.containers);
    const last = workspace.me && lastPlace(workspace.me.id, shown.id);
    if (last === TODAY_PLACE) {
      router.go({ todayHub: true }, { replace: true });
      return;
    }
    const chosen = listed.find((container) => container.id === last) ?? listed[0];
    if (chosen) router.go(placeRoute(chosen), { replace: true });
  });

  // Remember the active container for this workspace, or the hub of today opened from it.
  $effect(() => {
    const me = workspace.me;
    if (!me) return;
    if (router.route.kind === 'todayHub') {
      if (workspace.entered === 'ready' && workspace.info) {
        rememberPlace(me.id, workspace.info.id, TODAY_PLACE);
      }
      return;
    }
    if (showingTodayHub && shown) {
      rememberPlace(me.id, shown.id, TODAY_PLACE);
      return;
    }
    const listed = workspace.containers.find((container) => container.id === placeId);
    if (shown && listed) rememberPlace(me.id, shown.id, listed.id);
  });

  // What is opened, the latest first, for the start of the search; nothing of a diary.
  $effect(() => {
    const me = workspace.me;
    const opened = recentOfRoute(router.route);
    if (shown && me && opened) rememberRecent(me.id, shown.id, opened);
  });

  // The device's time zone, for who leaves it to follow the device: told once the workspace is ready, and again where it changes.
  followDeviceTimeZone(() => workspace);
</script>

<!-- What draws and puts in the board views of the bodies shown here. -->
{#if !processingSuspended}
  <BoardViewHost {workspace} {router} />
{/if}

{#if refused}
  <SignInNotice problem={refused} {onGoOn} {onOpenLinked} />
{:else if router.route.kind === 'operatorAdmin'}
  <NotFound {router} />
{:else if processingSuspended}
  <div
    class="grid h-full place-items-center p-6 text-center"
    data-testid="workspace-suspended-notice"
  >
    <div class="grid max-w-md justify-items-center gap-3">
      <p class="text-base font-medium text-destructive" role="alert">
        {m.account_privacy_suspended_title()}
      </p>
      <p class="text-sm text-muted-foreground">
        {m.account_privacy_suspended_workspace_hint()}
      </p>
      {#if onOpenSettings}
        <Button
          class="roomy:min-h-touch"
          data-testid="suspended-open-settings"
          onclick={onOpenSettings}
        >
          {m.account_privacy_open_settings()}
        </Button>
      {/if}
    </div>
  </div>
{:else if router.route.kind === 'meTime'}
  <LazyView chunk={myTimePageChunk}>
    {#snippet children(MyTimePage)}
      <MyTimePage {workspace} {router} />
    {/snippet}
  </LazyView>
{:else if showingTodayHub}
  <LazyView chunk={todayHubChunk}>
    {#snippet children(TodayHubPage)}
      <TodayHubPage {workspace} {router} />
    {/snippet}
  </LazyView>
{:else if router.route.kind === 'unknown' || (here && workspace.entered === 'missing')}
  <NotFound {router} />
{:else if here && workspace.entered === 'sso' && workspace.closed?.orgId}
  {@const orgId = workspace.closed.orgId}
  {#key orgId}
    <SsoRequired
      name={workspace.closed.title}
      others={openWorkspaces}
      onContinue={() => onSso(orgId)}
      {onOpenLinked}
      onGo={(workspaceId: string) => {
        router.go({ workspaceId });
      }}
    />
  {/key}
{:else if here && workspace.entered === 'password'}
  <OwnSpaceLocked
    username={workspace.me?.username ?? ''}
    onConfirm={(password: string) => confirmPassword(workspace, password)}
  />
{:else if !routeWorkspaceId && workspace.workspaces.length === 0}
  <div class="grid h-full place-items-center p-6 text-center">
    <p class="text-muted-foreground">{m.app_no_boards()}</p>
  </div>
{:else if here && workspace.entered === 'failed'}
  <div class="grid h-full place-items-center p-6 text-center" data-testid="enter-failed">
    <div>
      <p class="text-muted-foreground" role="alert">{m.app_problem_load()}</p>
      <Button
        class="mt-4 roomy:min-h-touch"
        onclick={() => {
          if (routeWorkspaceId) void workspace.enter(routeWorkspaceId);
        }}
      >
        {m.app_retry()}
      </Button>
    </div>
  </div>
{:else if !shown}
  <div class="grid h-full place-items-center p-6">
    <p class="text-muted-foreground" role="status">{m.app_loading()}</p>
  </div>
{:else if router.route.kind === 'studio'}
  <LazyView chunk={studioPageChunk}>
    {#snippet children(DocumentStudioPage)}
      <DocumentStudioPage {workspace} {router} />
    {/snippet}
  </LazyView>
{:else if router.route.kind === 'board'}
  <LazyView chunk={boardPageChunk}>
    {#snippet children(BoardPage)}
      <BoardPage {workspace} {router} />
    {/snippet}
  </LazyView>
{:else if router.route.kind === 'wiki'}
  <LazyView chunk={wikiPageChunk}>
    {#snippet children(WikiPage)}
      <WikiPage {workspace} {router} />
    {/snippet}
  </LazyView>
{:else if router.route.kind === 'course'}
  <LazyView chunk={coursePageChunk}>
    {#snippet children(CoursePage)}
      <CoursePage {workspace} {router} />
    {/snippet}
  </LazyView>
{:else if router.route.kind === 'trip'}
  {#key router.route.tripId}
    <LazyView chunk={tripPageChunk}>
      {#snippet children(TripPage)}
        <TripPage {workspace} {router} />
      {/snippet}
    </LazyView>
  {/key}
{:else if router.route.kind === 'reviewsToday' || router.route.kind === 'learningToday'}
  <NotFound {router} />
{:else if router.route.kind === 'graph'}
  {#if workspace.backend.graph && !isOwnSpace(shown)}
    {@const workspaceId = router.route.workspaceId}
    <LazyView chunk={graphPageChunk}>
      {#snippet children(GraphPage)}
        <GraphPage {workspace} {router} {workspaceId} />
      {/snippet}
    </LazyView>
  {:else}
    <NotFound {router} />
  {/if}
{:else if router.route.kind === 'diary'}
  {#key router.route.diaryId}
    <LazyView chunk={diaryPageChunk}>
      {#snippet children(DiaryPage)}
        <DiaryPage {workspace} {router} />
      {/snippet}
    </LazyView>
  {/key}
{:else}
  {@const own = isOwnSpace(shown)}
  <WorkspaceStart
    {own}
    name={own ? undefined : nameOfWorkspace(shown, m.shell_workspace_unnamed)}
    kinds={newKinds(workspace, own)}
    diary={Boolean(workspace.backend.diary)}
    {onAddBoard}
    onInvite={people && invitesPeople(workspace)
      ? () => {
          people.open = true;
        }
      : undefined}
  />
{/if}
