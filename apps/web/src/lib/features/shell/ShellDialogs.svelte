<!--
  Dialogs and overlays owned by `AppShell.svelte`: file transfers, the window of
  new things (`TemplatePicker`), account settings, activity records, and dev readout.
  Heavy dialogs load on demand when their `open` state becomes `true`.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { ContainerPlace } from '$lib/logic/urls.ts';
  import type { Container } from '$lib/logic/wire.ts';
  import { isOwnSpace } from '$lib/state/backend.ts';
  import type { ContainerDraft, NewKind } from '$lib/state/new-container.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import type { AuditRecord } from '$lib/state/organization.ts';

  import { devReadout } from './dev.svelte.ts';
  import {
    auditDialogChunk,
    devReadoutChunk,
    settingsDialogChunk,
    templatePickerChunk,
  } from './dialog-chunks.ts';
  import { shownSpaceName } from './space-names.ts';
  import ShortcutsDialog from './ShortcutsDialog.svelte';
  import Transfers from './Transfers.svelte';

  interface Props {
    workspace: Workspace;
    picking: boolean;
    settingsOpen: boolean;
    recordsOpen: boolean;
    shortcutsOpen?: boolean;
    worksHere: boolean;
    locales?: readonly string[] | undefined;
    language?: string | undefined;
    autoLocale?: string | undefined;
    onChooseLanguage?: ((setting: string) => void) | undefined;
    onSignOut?: (() => void) | undefined;
    onChangePassword?: ((oldPassword: string, newPassword: string) => Promise<void>) | undefined;
    accountSettings?: Snippet | undefined;
    adminHref?: string | undefined;
    onOpenOperatorAdmin?: (() => void) | undefined;
    containerHref: (container: ContainerPlace) => string;
    onOpenContainer: (container: ContainerPlace) => void;
    onCreate: (kind: NewKind, draft: ContainerDraft) => void;
    onFromTemplate: (template: Container, draft: ContainerDraft) => void;
    readRecords?: ((workspaceId: string) => Promise<AuditRecord[]>) | undefined;
  }

  let {
    workspace,
    picking = $bindable(),
    settingsOpen = $bindable(),
    recordsOpen = $bindable(),
    shortcutsOpen = $bindable(false),
    worksHere,
    locales,
    language,
    autoLocale,
    onChooseLanguage,
    onSignOut,
    onChangePassword,
    accountSettings,
    adminHref,
    onOpenOperatorAdmin,
    containerHref,
    onOpenContainer,
    onCreate,
    onFromTemplate,
    readRecords,
  }: Props = $props();

  $effect.pre(() => {
    if (devReadout.shown) devReadoutChunk.ensure();
  });
</script>

<Transfers {workspace} />

<LazyDialog chunk={templatePickerChunk} bind:open={picking}>
  {#snippet children(TemplatePicker)}
    <TemplatePicker
      bind:open={picking}
      {workspace}
      alone={isOwnSpace(workspace.info)}
      workspaceName={shownSpaceName(workspace, m.shell_workspace_unnamed)}
      {onCreate}
      {onFromTemplate}
      onEditTemplate={onOpenContainer}
    />
  {/snippet}
</LazyDialog>

<LazyDialog chunk={settingsDialogChunk} bind:open={settingsOpen}>
  {#snippet children(SettingsDialog)}
    <SettingsDialog
      bind:open={settingsOpen}
      {workspace}
      {locales}
      {language}
      {autoLocale}
      {onChooseLanguage}
      {onSignOut}
      {onChangePassword}
      account={accountSettings}
      {adminHref}
      {onOpenOperatorAdmin}
      {containerHref}
      onOpenContainer={(container: ContainerPlace) => {
        settingsOpen = false;
        onOpenContainer(container);
      }}
      onOpenRecords={readRecords && worksHere
        ? () => {
            settingsOpen = false;
            recordsOpen = true;
          }
        : undefined}
      onOpenShortcuts={worksHere
        ? () => {
            settingsOpen = false;
            shortcutsOpen = true;
          }
        : undefined}
    />
  {/snippet}
</LazyDialog>

{#if readRecords}
  {@const currentReadRecords = readRecords}
  <LazyDialog chunk={auditDialogChunk} bind:open={recordsOpen}>
    {#snippet children(AuditDialog)}
      <AuditDialog
        bind:open={recordsOpen}
        workspaceId={workspace.info?.id}
        locale={workspace.locale}
        readRecords={currentReadRecords}
      />
    {/snippet}
  </LazyDialog>
{/if}

{#if devReadout.shown && devReadoutChunk.value}
  {@const DevReadout = devReadoutChunk.value}
  <DevReadout />
{/if}

<ShortcutsDialog bind:open={shortcutsOpen} />
