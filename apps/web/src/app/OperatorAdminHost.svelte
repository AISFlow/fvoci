<!--
  SaaS operator compliance console host (`/admin`): loaded inside its own
  `LazyChunk` so non-administrators never download operator UI or API code.
-->
<script lang="ts">
  import { onMount } from 'svelte';

  import OperatorAdminPage from '$lib/features/operator-admin/OperatorAdminPage.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { confirmPassword } from '$lib/state/account.ts';
  import { isSignedOut, type OperatorAdminApi } from '$lib/state/backend.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';

  import NotFound from './NotFound.svelte';
  import type { Router } from './router.svelte.ts';

  interface Props {
    workspace: Workspace;
    loadApi: () => Promise<OperatorAdminApi>;
    router: Router;
    onPoliciesUpdated: () => void;
  }

  let { workspace, loadApi, router, onPoliciesUpdated }: Props = $props();

  let store = $state.raw<OperatorAdminStore | undefined>(undefined);
  let loadFailed = $state(false);
  let alive = true;

  async function mountStore(): Promise<void> {
    loadFailed = false;
    try {
      const api = await loadApi();
      if (!alive) return;
      const made = new OperatorAdminStore(api, {
        report: (action, error) => {
          workspace.report(action, error);
        },
        onPoliciesUpdated,
      });
      store = made;
      await made.load();
    } catch {
      if (alive) loadFailed = true;
    }
  }

  onMount(() => {
    void mountStore();
    return () => {
      alive = false;
    };
  });

  async function confirmStepUp(password: string): Promise<void> {
    try {
      await confirmPassword(workspace, password);
    } catch (error) {
      if (isSignedOut(error)) {
        workspace.report('load', error);
        return;
      }
      throw error;
    }
    await store?.afterStepUpConfirmed();
  }
</script>

{#if store?.status === 'forbidden'}
  <main class="grid min-h-dvh">
    <NotFound {router} />
  </main>
{:else if store}
  <OperatorAdminPage
    {store}
    username={workspace.me?.username ?? ''}
    hasPassword={workspace.me?.hasPassword}
    locale={workspace.locale}
    timeZone={workspace.regional.timeZone}
    homeHref={router.href({})}
    onGoHome={() => {
      router.go({});
    }}
    onConfirmPassword={confirmStepUp}
  />
{:else if loadFailed}
  <main class="grid min-h-dvh place-items-center p-4">
    <div class="text-center">
      <p class="text-muted-foreground" role="alert">{m.operator_load_failed()}</p>
      <Button class="mt-4 roomy:min-h-touch" onclick={() => void mountStore()}>
        {m.operator_retry()}
      </Button>
    </div>
  </main>
{:else}
  <main class="grid min-h-dvh place-items-center p-4">
    <p class="text-muted-foreground" role="status">{m.operator_loading()}</p>
  </main>
{/if}
