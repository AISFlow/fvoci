<!--
  The document studio at its address (`/w/{workspace}/containers/{container}/files/{file}/studio`),
  fetched the first time it is opened (WorkspacePane.svelte). It is reached
  through the pane's gates (a workspace closed by SSO or a password, one not
  there), like any screen of the workspace; a file not there for the reader
  says so in the studio. Tabs go from one document's address to another's in
  place, so that Back leaves the studio; back from the studio is to the
  file's board, wiki, course or diary.
-->
<script lang="ts">
  import DocumentStudio from '$lib/features/document-studio/DocumentStudio.svelte';
  import type { StudioTab } from '$lib/features/document-studio/studio-tabs.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  import { placeRoute, type Router } from './router.svelte.ts';

  interface Props {
    workspace: Workspace;
    router: Router;
  }

  let { workspace, router }: Props = $props();

  const route = $derived(router.route.kind === 'studio' ? router.route : undefined);
  const containerOf = (id: string) => workspace.containers.find((container) => container.id === id);
  const back = $derived.by(() => {
    if (!route) return undefined;
    const container = containerOf(route.containerId);
    return container ? placeRoute(container) : { workspaceId: route.workspaceId };
  });
</script>

{#if route}
  {@const workspaceId = route.workspaceId}
  <!-- Another workspace's studio is another studio: its tabs are its own. -->
  {#key workspaceId}
    <DocumentStudio
      {workspace}
      containerId={route.containerId}
      fileId={route.fileId}
      regional={workspace.regional}
      hrefOf={(tab: StudioTab) => router.href({ workspaceId, ...tab })}
      onOpenTab={(tab: StudioTab) => {
        router.go({ workspaceId, ...tab }, { replace: true });
      }}
      backHref={back ? router.href(back) : undefined}
      onBack={() => {
        if (back) router.go(back);
      }}
      containerHref={(id: string) => {
        const container = containerOf(id);
        return container ? router.href(placeRoute(container)) : undefined;
      }}
    />
  {/key}
{/if}
