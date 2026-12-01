<!--
  App-supplied top-bar tools rendered inside `AppShell`'s `search` slot:
  active personal timer pill, workspace search, and notification bell.
-->
<script lang="ts" module>
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  const timeHostChunk = new LazyChunk(() => import('./TimeHost.svelte'));
</script>

<script lang="ts">
  import type { Workspace, WorkspaceInfo } from '$lib/state/index.ts';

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
  }

  let { workspace, router, openWorkspaces, onOpenLinked, onSso }: Props = $props();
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
