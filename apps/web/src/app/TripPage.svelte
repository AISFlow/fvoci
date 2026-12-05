<!--
  One trip (`/w/<workspace>/trips/<trip>?tab=…`): the trip screen of
  `features/trip/` over its store, its files from the workspace (vouchers and
  receipts, opened in the file viewer), and the companions' link of
  `features/shell/` (`SharePublicLink`) for one who may share the trip.
  Fetched as its own chunk the first time a trip is opened.
-->
<script lang="ts">
  import LinkIcon from '@lucide/svelte/icons/link';
  import XIcon from '@lucide/svelte/icons/x';
  import { untrack } from 'svelte';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import SharePublicLink from '$lib/features/shell/SharePublicLink.svelte';
  import { tripFiles } from '$lib/features/trip/trip-files.ts';
  import type { TripTabName } from '$lib/features/trip/trip-format.ts';
  import TripScreen from '$lib/features/trip/TripScreen.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import { nameWindow } from '$lib/layout/window-title.svelte.ts';
  import { isOwnSpace } from '$lib/state/backend.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import { takeImportNote } from '$lib/state/trip-create.ts';
  import { TripStore } from '$lib/state/trip.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';

  import NotFound from './NotFound.svelte';
  import type { Router, TripTab } from './router.svelte.ts';

  let { workspace, router }: { workspace: Workspace; router: Router } = $props();

  const route = $derived(router.route.kind === 'trip' ? router.route : undefined);
  const workspaceId = $derived(route?.workspaceId);
  const tripId = $derived(route?.tripId);
  const tab = $derived<TripTabName>(route?.tripTab ?? 'plan');
  const store = $derived(
    workspaceId && tripId ? new TripStore(workspace.backend, workspaceId, tripId) : undefined,
  );
  const files = $derived(
    tripId ? tripFiles(workspace.backend, tripId, m.trip_voucher()) : undefined,
  );

  // Read while it is shown, and the shell's container on the page: the board shown before lets go.
  $effect(() => {
    const opened = store;
    if (!opened) return;
    const deactivate = untrack(() => {
      opened.open();
      return workspace.activateContainer(opened);
    });
    return () => {
      opened.close();
      deactivate();
    };
  });

  nameWindow(() => [store?.snapshot?.container.title || m.trip_untitled()]);

  /** What the sheet a new trip was read from gave, told until put away (the page is per trip). */
  let importNote = $state.raw(untrack(() => (tripId ? takeImportNote(tripId) : undefined)));

  let sharing = $state(false);
  let shareVersion = $state(0);
  closeOnBack(
    () => sharing,
    () => {
      sharing = false;
    },
  );

  function goToTab(next: TripTabName): void {
    if (!workspaceId || !tripId) return;
    const tripTab: TripTab | undefined = next === 'plan' ? undefined : next;
    router.go({ workspaceId, tripId, tripTab }, { replace: true });
  }
</script>

<!-- What the sheet gave, said under the trip's bar. -->
{#snippet imported()}
  {#if importNote}
    <span data-testid="trip-imported">
      {m.trip_imported({
        stops: importNote.counts.stops,
        bookings: importNote.counts.bookings,
        expenses: importNote.counts.expenses,
        travelers: importNote.counts.travelers,
        items: importNote.counts.packingItems,
      })}
    </span>
    <button type="button" class="import-close" onclick={() => (importNote = undefined)}>
      {m.ui_close()}
    </button>
    {#if importNote.warnings.length > 0}
      <details class="import-skipped" data-testid="trip-import-skipped">
        <summary>{m.trip_import_skipped({ count: importNote.warnings.length })}</summary>
        <ul>
          {#each importNote.warnings as warning, index (index)}<li>{warning}</li>{/each}
        </ul>
      </details>
    {/if}
  {/if}
{/snippet}

{#if !store || store.status === 'missing'}
  <NotFound {router} />
{:else if store.status === 'failed'}
  <div class="grid h-full place-items-center p-6 text-center">
    <div>
      <p class="text-muted-foreground" role="alert">{m.app_problem_load()}</p>
      <Button class="mt-4 roomy:min-h-touch" onclick={() => void store.load()}>
        {m.app_retry()}
      </Button>
    </div>
  </div>
{:else if !store.snapshot || !files}
  <div class="grid h-full place-items-center p-6">
    <p class="text-muted-foreground" role="status">{m.app_loading()}</p>
  </div>
{:else}
  <TripScreen
    trip={store.snapshot}
    edit={store}
    {files}
    locale={workspace.locale}
    {tab}
    onTab={goToTab}
    own={isOwnSpace(workspace.info)}
    notice={importNote ? imported : undefined}
  >
    {#snippet tools()}
      {#if store.canShare}
        <Button
          variant="ghost"
          size="sm"
          class="roomy:min-h-touch"
          data-testid="trip-share"
          onclick={() => {
            shareVersion += 1;
            sharing = true;
          }}
        >
          <LinkIcon />
          {m.trip_share_companions()}
        </Button>
      {/if}
    {/snippet}
  </TripScreen>
  <Dialog.Root bind:open={sharing}>
    <Dialog.Content
      showCloseButton={false}
      data-testid="trip-share-dialog"
      class="w-[min(36rem,calc(100%-2rem))] max-w-none sm:max-w-none"
    >
      <Dialog.Header class="flex-row items-start gap-2">
        <div class="min-w-0 flex-1">
          <Dialog.Title class="text-base font-semibold">{m.trip_share_companions()}</Dialog.Title>
          <Dialog.Description class="text-muted-foreground">
            {m.trip_share_hint()}
          </Dialog.Description>
        </div>
        <Dialog.Close>
          {#snippet child({ props }: { props: Record<string, unknown> })}
            <IconButton {...props} label={m.ui_close()}><XIcon /></IconButton>
          {/snippet}
        </Dialog.Close>
      </Dialog.Header>
      <SharePublicLink
        {workspace}
        containerId={store.tripId}
        linkOnly={true}
        openVersion={shareVersion}
        linkOf={(readToken: string) =>
          new URL(router.href({ boardId: store.tripId, readToken }), location.href).href}
      />
    </Dialog.Content>
  </Dialog.Root>
{/if}

<style>
  .import-close {
    margin-inline-start: auto;
    min-height: 2.75rem;
    padding: 0 0.5rem;
    text-decoration: underline;
  }
  .import-skipped {
    flex-basis: 100%;
  }
  .import-skipped > summary {
    min-height: 2.75rem;
    display: flex;
    align-items: center;
    cursor: pointer;
  }
  .import-skipped ul {
    padding-inline-start: 1.25rem;
    list-style: disc;
    overflow-wrap: anywhere;
  }
</style>
