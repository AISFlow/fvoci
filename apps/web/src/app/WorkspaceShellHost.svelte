<!--
  The signed-in workspace shell (`AppShell`, `TopBarTools`, `WorkspacePane`,
  `PasswordNoticeHost`, `NextCardToast`, `FileViewerHost`, and lazy `AccountSettings`),
  split from `App.svelte` so pre-authentication screens do not download the shell.
-->
<script lang="ts" module>
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  const accountSettingsChunk = new LazyChunk(() => import('./AccountSettings.svelte'));
  const passwordNoticeChunk = new LazyChunk(() => import('./PasswordNoticeHost.svelte'));
  const boardFormsChunk = new LazyChunk(
    () => import('$lib/features/forms/BoardFormsSection.svelte'),
  );

  /** The address of the page asked for the privacy settings, and they were opened: once a page. */
  let privacySettingsTaken = false;
</script>

<script lang="ts">
  import { onMount } from 'svelte';

  import FileViewerHost from '$lib/components/file-viewer/FileViewerHost.svelte';
  import { viewing } from '$lib/components/file-viewer/viewing.svelte.ts';
  import type { FilePlace } from '$lib/file-viewer/session.svelte.ts';
  import { daysLeft } from '$lib/features/account/account-deletion.ts';
  import {
    asksForPrivacySettings,
    withoutPrivacySettingsAsked,
  } from '$lib/features/account/collection-sources.ts';
  import ReconsentBanner from '$lib/features/account/ReconsentBanner.svelte';
  import NextCardToast from '$lib/features/card/NextCardToast.svelte';
  import AppShell, { type PaneTools } from '$lib/features/shell/AppShell.svelte';
  import {
    provideBoardShareSection,
    type BoardShareSection,
  } from '$lib/features/shell/board-share-section.ts';
  import { paneCovered } from '$lib/layout/over-pane.svelte.ts';
  import { reconsentStatusOf, type LegalPolicy } from '$lib/logic/legal-links.ts';
  import type { ContainerPlace } from '$lib/logic/urls.ts';
  import { passwordChanged, recordReconsent } from '$lib/state/account.ts';
  import {
    isOwnSpace,
    type Account,
    type LinkedIdentity,
    type PersonalPrivacy,
    type WorkspaceInfo,
  } from '$lib/state/backend.ts';
  import { startOrganization } from '$lib/state/workspace-entry.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import type { Organizations } from '$lib/state/organization.ts';

  import type { Administered } from './administered.svelte.ts';
  import { forgetUser } from './last-workspace.ts';
  import LazyView from './LazyView.svelte';
  import { browserLocale, followAccountLanguage, locales, shownLanguage } from './locale.ts';
  import { favoritePlaces } from './places.ts';
  import { warmPage } from './preload.ts';
  import Problems from './Problems.svelte';
  import { placeRoute, shownContainerId, type Router } from './router.svelte.ts';
  import TopBarTools from './TopBarTools.svelte';
  import WorkspacePane from './WorkspacePane.svelte';

  interface Props {
    workspace: Workspace;
    account: Account | undefined;
    organizations: Organizations | undefined;
    administered: Administered;
    router: Router;
    initialSearch: string;
    openWorkspaces: readonly (WorkspaceInfo & { href: string })[];
    refused: string | null;
    onClearRefusal: () => void;
    justLinked: boolean;
    linkedAsked: boolean;
    onOpenLinked: () => void;
    settingsOpen: boolean;
    signedIn: <T>(doing: () => Promise<T>) => Promise<T>;
    onProvider: (orgId: string, linkPassword?: string) => Promise<void>;
    onSignOut: () => void;
    onLeaveAccount: () => void;
    policyRevision?: number;
  }

  let {
    workspace,
    account,
    organizations,
    administered,
    router,
    initialSearch,
    openWorkspaces,
    refused,
    onClearRefusal,
    justLinked,
    linkedAsked,
    onOpenLinked,
    settingsOpen = $bindable(),
    signedIn,
    onProvider,
    onSignOut,
    onLeaveAccount,
    policyRevision = 0,
  }: Props = $props();

  const privacy = $derived(account ?? workspace.backend.privacy);
  // A board's share dialog draws its intake forms, fetched the first time one opens.
  provideBoardShareSection(boardForms);
  const formUrl = (token: string): string =>
    new URL(router.href({ formToken: token }), location.href).href;
  const isOperatorAdmin = $derived(workspace.me?.isAdmin === true);
  let legalPolicy = $state.raw<LegalPolicy | undefined>(undefined);
  let policyGen = 0;

  async function refreshLegalPolicy(
    source: PersonalPrivacy | undefined,
    meId: string | undefined,
  ): Promise<void> {
    const gen = ++policyGen;
    if (!source || !meId) {
      legalPolicy = undefined;
      return;
    }
    try {
      const loaded = await source.legalPolicy();
      if (gen === policyGen) legalPolicy = loaded;
    } catch {
      if (gen === policyGen) legalPolicy = undefined;
    }
  }

  $effect(() => {
    const source = privacy;
    const meId = workspace.me?.id;
    if (policyRevision < 0) return;
    void refreshLegalPolicy(source, meId);
    return () => {
      policyGen += 1;
    };
  });

  const reconsentStatus = $derived(reconsentStatusOf(legalPolicy, workspace.me));

  $effect.pre(() => {
    if (settingsOpen && privacy) accountSettingsChunk.ensure();
  });

  /** The settings were opened at their privacy part, by the yearly privacy notice's link. */
  let privacyAsked = $state(false);

  onMount(() => {
    // The shell comes again after a sign-out and in: what the address asked is done.
    if (privacySettingsTaken || !asksForPrivacySettings(initialSearch)) return;
    privacySettingsTaken = true;
    privacyAsked = true;
    settingsOpen = true;
    // Told once: a reload does not open them again.
    const address = withoutPrivacySettingsAsked(location.href);
    if (address !== undefined) history.replaceState(history.state, '', address);
  });

  // Drops any open or in-flight file viewer/editor when the workspace locks or leaves its container.
  const activeContainerId = $derived(shownContainerId(router.route));
  const viewingScope = $derived(
    !workspace.me?.processingSuspendedAt &&
      workspace.entered === 'ready' &&
      workspace.info &&
      activeContainerId
      ? `${workspace.info.id}/${activeContainerId}`
      : undefined,
  );
  viewing.followScope(() => viewingScope);

  const unlink = (identity: LinkedIdentity, password: string): Promise<void> =>
    signedIn(() => account?.unlinkIdentity(identity, password) ?? Promise.resolve());

  /**
   * Saves the language to the account and shows the page in it. A refusal
   * leaves the page as it is, and says so (`changeSettings`).
   */
  async function chooseLanguage(setting: string): Promise<void> {
    await workspace.changeSettings({ language: setting });
    if (workspace.settings.language === setting) followAccountLanguage(setting);
  }

  async function askDeletion(username: string, password: string): Promise<void> {
    const due = await signedIn(async () => account?.requestDeletion(username, password));
    if (workspace.me) forgetUser(workspace.me.id);
    onLeaveAccount();
    router.restart({}, { query: `account_leaving=${daysLeft(due ?? 0, Date.now())}` });
  }

  /** Starts an organization from the switcher, and goes to its workspace. */
  async function createOrganization(name: string): Promise<void> {
    if (!organizations) return;
    const api = organizations;
    const made = await signedIn(() =>
      startOrganization(workspace, (named) => api.createOrganization(named), name),
    );
    administered.started(made.orgId);
    router.go({ workspaceId: made.id });
  }

  const openContainer = (container: ContainerPlace): void => {
    router.openContainer(container);
  };
  const openTime = (): void => {
    router.go({ meTime: true });
  };
  const openTodayHub = (): void => {
    router.go({ todayHub: true });
  };
  const openGraph = (): void => {
    const workspaceId = workspace.info?.id;
    if (workspaceId) router.go({ kind: 'graph', workspaceId });
  };
  const openOperatorAdmin = (): void => {
    router.go({ operatorAdmin: true });
  };

  async function agreeToPolicies(): Promise<void> {
    if (!privacy || !legalPolicy) return;
    const activePrivacy = privacy;
    await recordReconsent(
      workspace,
      (request) => signedIn(() => activePrivacy.reconsent(request)),
      {
        acceptedTerms: Boolean(legalPolicy.terms || legalPolicy.termsVersion !== ''),
        acceptedPrivacy: Boolean(legalPolicy.privacy || legalPolicy.privacyVersion !== ''),
        confirmedAge: true,
      },
    );
  }
  let shortcutsOpen = $state(false);
</script>

{#snippet accountSettings()}
  {#if privacy}
    <LazyView chunk={accountSettingsChunk}>
      {#snippet children(AccountSettings)}
        <AccountSettings
          {workspace}
          {account}
          {privacy}
          {router}
          {signedIn}
          onLink={(orgId: string, password: string) => signedIn(() => onProvider(orgId, password))}
          onUnlink={unlink}
          {justLinked}
          {linkedAsked}
          {privacyAsked}
          onDelete={askDeletion}
          onLeft={(orgId: string) => {
            administered.left(orgId);
          }}
        />
      {/snippet}
    </LazyView>
  {/if}
{/snippet}

{#snippet boardForms({ workspace: shown, board }: BoardShareSection)}
  {#if shown.backend.boardForms}
    <LazyView chunk={boardFormsChunk} quiet>
      {#snippet children(BoardFormsSection)}
        <BoardFormsSection workspace={shown} {board} {formUrl} />
      {/snippet}
    </LazyView>
  {/if}
{/snippet}

{#snippet policyBanner()}
  {#if legalPolicy && privacy && reconsentStatus.required}
    <ReconsentBanner
      policy={legalPolicy}
      status={reconsentStatus}
      onAgree={agreeToPolicies}
      inert={paneCovered()}
    />
  {/if}
{/snippet}

<AppShell
  {workspace}
  {initialSearch}
  orgHref={administered.orgId ? router.href({ orgId: administered.orgId }) : undefined}
  adminHref={isOperatorAdmin ? router.href({ operatorAdmin: true }) : undefined}
  onOpenOperatorAdmin={isOperatorAdmin ? openOperatorAdmin : undefined}
  banner={reconsentStatus.required ? policyBanner : undefined}
  onSwitchWorkspace={(workspaceId: string) => {
    router.go({ workspaceId });
  }}
  onCreateOrganization={organizations ? createOrganization : undefined}
  readRecords={organizations
    ? (workspaceId: string) => organizations.workspaceRecords(workspaceId)
    : undefined}
  containerId={shownContainerId(router.route)}
  meTime={router.route.kind === 'meTime'}
  timeHref={workspace.backend.time ? router.href({ meTime: true }) : undefined}
  onOpenTime={openTime}
  todayHub={{
    active:
      router.route.kind === 'todayHub' ||
      (Boolean(workspace.backend.course) &&
        (router.route.kind === 'learningToday' || router.route.kind === 'reviewsToday')),
    onOpen: openTodayHub,
  }}
  graph={workspace.backend.graph
    ? { active: router.route.kind === 'graph', onOpen: openGraph }
    : undefined}
  containerHref={(container: ContainerPlace) => router.href(placeRoute(container))}
  favoritePlaces={workspace.backend.favorites
    ? favoritePlaces(router, () => workspace.info?.id)
    : undefined}
  sharedHref={(containerId: string, readToken: string) =>
    router.href({ boardId: containerId, readToken })}
  onOpenContainer={openContainer}
  {locales}
  language={shownLanguage(workspace.settings.language)}
  autoLocale={browserLocale()}
  onChooseLanguage={(setting: string) => void chooseLanguage(setting)}
  onSignOut={account ? onSignOut : undefined}
  onChangePassword={account
    ? (oldPassword: string, newPassword: string) =>
        signedIn(async () => {
          await account.changePassword(oldPassword, newPassword);
          await passwordChanged(workspace, newPassword);
        })
    : undefined}
  accountSettings={privacy ? accountSettings : undefined}
  bind:settingsOpen={
    () => settingsOpen,
    (open: boolean) => {
      settingsOpen = open;
      // Asked for once: the next opening is the reader's own.
      if (!open) privacyAsked = false;
    }
  }
  bind:shortcutsOpen
  onWarm={warmPage}
>
  {#snippet search(shown: Workspace)}
    <TopBarTools
      workspace={shown}
      {router}
      {openWorkspaces}
      {onOpenLinked}
      onSso={(id: string) => onProvider(id)}
      onOpenShortcuts={() => {
        shortcutsOpen = true;
      }}
    />
  {/snippet}
  {#snippet children({ workspace: shown, addBoard }: PaneTools)}
    <WorkspacePane
      workspace={shown}
      {router}
      {refused}
      onAddBoard={addBoard}
      onOpenSettings={() => {
        settingsOpen = true;
      }}
      onGoOn={() => {
        onClearRefusal();
        router.go({}, { replace: true });
      }}
      {onOpenLinked}
      {openWorkspaces}
      onSso={(orgId: string) => onProvider(orgId)}
    />
    <!-- After the pane: drawn at its foot, it comes after it when tabbing too. -->
    {#if account && (isOwnSpace(workspace.info) || passwordNoticeChunk.value)}
      {@const currentAccount = account}
      <LazyView chunk={passwordNoticeChunk} quiet>
        {#snippet children(PasswordNoticeHost)}
          <PasswordNoticeHost workspace={shown} account={currentAccount} {onProvider} />
        {/snippet}
      </LazyView>
    {/if}
  {/snippet}
</AppShell>
<Problems {workspace} />
<NextCardToast {workspace} />
<FileViewerHost
  regional={workspace.regional}
  onStudio={({ containerId, fileId }: FilePlace) => {
    const workspaceId = workspace.info?.id;
    if (workspaceId) router.go({ workspaceId, containerId, fileId });
  }}
/>
