<!--
  The shell on a phone, kept by a page that outlives it, as the app keeps it:
  whether the page's settings are open is said beside it (`harness-settings-open`),
  and the page can take the shell away (`harness-hide-shell`).
-->
<script lang="ts">
  import { createRawSnippet } from 'svelte';

  import AppShell from '$lib/features/shell/AppShell.svelte';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  let { workspace }: { workspace: Workspace } = $props();
  const children = createRawSnippet(() => ({
    render: () => '<div data-testid="pane-stub"></div>',
  }));
  let settingsOpen = $state(false);
  let shown = $state(true);
</script>

{#if shown}
  <AppShell
    {workspace}
    containerId={undefined}
    containerHref={() => '/w/test'}
    sharedHref={() => '/shared/test'}
    onOpenContainer={() => undefined}
    bind:settingsOpen
    {children}
  />
{/if}
<p data-testid="harness-settings-open">{String(settingsOpen)}</p>
<button type="button" data-testid="harness-hide-shell" onclick={() => (shown = false)}>hide</button>
