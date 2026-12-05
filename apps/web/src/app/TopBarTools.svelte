<!--
  App-supplied top-bar tools rendered inside `AppShell`'s `search` slot:
  active personal timer pill, workspace search, notification bell, and desktop
  keyboard shortcuts trigger (with idempotent intent prefetch on hover/focus).
-->
<script lang="ts" module>
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  const timeHostChunk = new LazyChunk(() => import('./TimeHost.svelte'));
</script>

<script lang="ts">
  import KeyboardIcon from '@lucide/svelte/icons/keyboard';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { shortcutsDialogBodyChunk } from '$lib/features/shell/dialog-chunks.ts';
  import { shortcutsKeysLabel, shortcutsKeysNames } from '$lib/features/shell/shortcuts-keys.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { WorkspaceInfo } from '$lib/state/backend.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  import LazyView from './LazyView.svelte';
  import NotificationsHost from './NotificationsHost.svelte';
  import type { Router } from './router.svelte.ts';
  import WorkspaceSearch from './WorkspaceSearch.svelte';

  interface Props {
    workspace: Workspace;
    router: Router;
    openWorkspaces: readonly (WorkspaceInfo & { href: string })[];
    onOpenLinked: () => void;
    onSso: (orgId: string) => Promise<void>;
    onOpenShortcuts?: (() => void) | undefined;
    /** Optional chunk override for intent-prefetch tests. */
    shortcutsChunk?: Pick<LazyChunk<unknown>, 'load'> | undefined;
  }

  let {
    workspace,
    router,
    openWorkspaces,
    onOpenLinked,
    onSso,
    onOpenShortcuts,
    shortcutsChunk = shortcutsDialogBodyChunk,
  }: Props = $props();

  const keys = shortcutsKeysLabel();
  const canShowShortcuts = $derived(
    onOpenShortcuts !== undefined && workspace.entered === 'ready' && workspace.info !== undefined,
  );

  function warmShortcuts(): void {
    if (!canShowShortcuts) return;
    shortcutsChunk.load();
  }
</script>

{#if workspace.backend.time}
  <LazyView chunk={timeHostChunk} quiet>
    {#snippet children(TimeHost)}
      <TimeHost {workspace} {router} {openWorkspaces} {onOpenLinked} {onSso} />
    {/snippet}
  </LazyView>
{/if}
<WorkspaceSearch {workspace} {router} />
<NotificationsHost {workspace} {router} />
{#if canShowShortcuts}
  <IconButton
    label={m.shell_shortcuts()}
    title={m.shell_shortcuts_keys({ keys })}
    data-testid="open-shortcuts"
    aria-haspopup="dialog"
    aria-keyshortcuts={shortcutsKeysNames()}
    class="@max-view-row/pane:hidden"
    onpointerenter={warmShortcuts}
    onfocusin={warmShortcuts}
    onclick={() => onOpenShortcuts?.()}
  >
    <KeyboardIcon />
  </IconButton>
{/if}
