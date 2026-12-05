<!--
  The knowledge graph of the workspace in the address, loaded on demand: the
  screen is the feature's (WorkspaceGraphPage.svelte); where a node opens is
  the address's (graph-route.ts).
-->
<script lang="ts">
  import WorkspaceGraphPage from '$lib/features/graph/WorkspaceGraphPage.svelte';
  import type { GraphNode } from '$lib/state/graph-types.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  import { routeOf } from './graph-route.ts';
  import type { Router } from './router.svelte.ts';

  let {
    workspace,
    router,
    workspaceId,
  }: { workspace: Workspace; router: Router; workspaceId: string } = $props();
</script>

{#key workspaceId}
  <WorkspaceGraphPage
    {workspace}
    {workspaceId}
    hrefOf={(node: GraphNode) => router.href(routeOf(workspaceId, node))}
    onOpen={(node: GraphNode) => {
      router.go(routeOf(workspaceId, node));
    }}
  />
{/key}
