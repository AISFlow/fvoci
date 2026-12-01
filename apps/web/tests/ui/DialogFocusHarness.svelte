<!--
  Test harness for `open`-bound dialog focus restoration across:
  - direct button trigger (`NameDialog`)
  - `"…"` `ActionMenu` items (`run` and `afterClose`)
  - asynchronous `LazyDialog` chunks
  - chained dialogs (`firstOpen = false; secondOpen = true`)
  - triggers that unmount while the dialog is open (nearest focusable ancestor vs `<main>`)
-->
<script lang="ts">
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';
  import ConfirmDialog from '$lib/components/confirm/ConfirmDialog.svelte';
  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';
  import ActionMenu from '$lib/components/menu/ActionMenu.svelte';
  import type { MenuAction } from '$lib/components/menu/actions.ts';
  import BottomSheet from '$lib/components/sheet/BottomSheet.svelte';
  import NameDialog from '$lib/features/organization/NameDialog.svelte';
  import * as Dialog from '$lib/ui/dialog/index.js';

  const noop = (): void => undefined;

  const lazyNameChunk = new LazyChunk(async () => {
    await new Promise((resolve) => setTimeout(resolve, 10));
    return import('$lib/features/organization/NameDialog.svelte');
  });

  let directOpen = $state(false);
  let menuRunOpen = $state(false);
  let menuAfterOpen = $state(false);
  let mobileSheetOpen = $state(false);
  let lazyOpen = $state(false);
  let chainFirstOpen = $state(false);
  let chainSecondOpen = $state(false);
  let unmountingOpen = $state(false);
  let mainFallbackOpen = $state(false);
  let disabledFallbackOpen = $state(false);
  let hiddenFallbackOpen = $state(false);
  let parentWithConfirmOpen = $state(false);
  let nestedConfirmOpen = $state(false);

  let showAncestorButton = $state(true);
  let showMainOnlyButton = $state(true);
  let triggerDisabled = $state(false);
  let triggerAriaHidden = $state(false);

  const nestedMenuActions = $derived<MenuAction[]>([
    {
      id: 'delete-from-parent',
      label: 'Delete from parent',
      run: () => {
        nestedConfirmOpen = true;
      },
    },
  ]);

  const menuActions = $derived<MenuAction[]>([
    {
      id: 'open-via-run',
      label: 'Open via run',
      run: () => {
        menuRunOpen = true;
      },
    },
    {
      id: 'open-via-after-close',
      label: 'Open via afterClose',
      afterClose: () => {
        menuAfterOpen = true;
      },
    },
  ]);
</script>

<main id="main-content" tabindex="-1" data-testid="harness-main">
  <button
    type="button"
    data-testid="direct-trigger"
    onclick={() => {
      directOpen = true;
    }}
  >
    Rename workspace
  </button>

  <ActionMenu title="More actions" actions={menuActions}>
    {#snippet trigger(props: Record<string, unknown>)}
      <button {...props} type="button" data-testid="menu-trigger">More actions</button>
    {/snippet}
  </ActionMenu>

  <ActionMenu title="Mobile actions" actions={menuActions} presentation="sheet">
    {#snippet trigger(props: Record<string, unknown>)}
      <button {...props} type="button" data-testid="sheet-menu-trigger">Mobile actions</button>
    {/snippet}
  </ActionMenu>

  <button
    type="button"
    data-testid="mobile-sheet-trigger"
    onclick={() => {
      mobileSheetOpen = true;
    }}
  >
    Open mobile sheet
  </button>

  <button
    type="button"
    data-testid="lazy-trigger"
    onclick={() => {
      lazyOpen = true;
    }}
  >
    Open lazy dialog
  </button>

  <button
    type="button"
    data-testid="chain-trigger"
    onclick={() => {
      chainFirstOpen = true;
    }}
  >
    Open settings
  </button>

  <div role="grid" aria-label="Items">
    <div role="row">
      <div role="gridcell" tabindex="0" data-testid="focusable-ancestor">
        {#if showAncestorButton}
          <button
            type="button"
            data-testid="vanishing-with-ancestor"
            onclick={() => {
              unmountingOpen = true;
            }}
          >
            Vanishing item
          </button>
        {/if}
      </div>
    </div>
  </div>

  <div>
    {#if showMainOnlyButton}
      <button
        type="button"
        data-testid="vanishing-to-main"
        onclick={() => {
          mainFallbackOpen = true;
        }}
      >
        Vanishing row
      </button>
    {/if}
  </div>

  <button
    type="button"
    data-testid="disabling-trigger"
    disabled={triggerDisabled}
    onclick={() => {
      disabledFallbackOpen = true;
    }}
  >
    Disabling row
  </button>

  <div aria-hidden={triggerAriaHidden ? 'true' : undefined}>
    <button
      type="button"
      data-testid="hiding-trigger"
      onclick={() => {
        hiddenFallbackOpen = true;
      }}
    >
      Hiding row
    </button>
  </div>

  <button
    type="button"
    data-testid="parent-confirm-trigger"
    onclick={() => {
      parentWithConfirmOpen = true;
    }}
  >
    Manage item
  </button>
</main>

<NameDialog bind:open={directOpen} title="Rename workspace" initial="Acme" onSubmit={noop} />

<ConfirmDialog
  bind:open={menuRunOpen}
  title="Confirm from run"
  description="Opened synchronously from ActionMenu.run"
  confirmLabel="OK"
  onConfirm={() => {
    menuRunOpen = false;
  }}
/>

<NameDialog
  bind:open={menuAfterOpen}
  title="Rename from afterClose"
  initial="Beta"
  onSubmit={noop}
/>

<BottomSheet bind:open={mobileSheetOpen} title="Day tasks">
  <p>390px compact sheet body</p>
</BottomSheet>

<LazyDialog chunk={lazyNameChunk} bind:open={lazyOpen}>
  {#snippet children(LoadedNameDialog)}
    <LoadedNameDialog bind:open={lazyOpen} title="Lazy rename" initial="Gamma" onSubmit={noop} />
  {/snippet}
</LazyDialog>

<Dialog.Root bind:open={chainFirstOpen}>
  <Dialog.Content data-testid="chain-first-dialog">
    <Dialog.Header>
      <Dialog.Title>First dialog</Dialog.Title>
    </Dialog.Header>
    <button
      type="button"
      data-testid="open-second-dialog"
      onclick={() => {
        chainFirstOpen = false;
        chainSecondOpen = true;
      }}
    >
      Activity records
    </button>
  </Dialog.Content>
</Dialog.Root>

<Dialog.Root bind:open={chainSecondOpen}>
  <Dialog.Content data-testid="chain-second-dialog">
    <Dialog.Header>
      <Dialog.Title>Second dialog</Dialog.Title>
    </Dialog.Header>
    <button
      type="button"
      data-testid="close-second-dialog"
      onclick={() => {
        chainSecondOpen = false;
      }}
    >
      Done
    </button>
  </Dialog.Content>
</Dialog.Root>

<Dialog.Root bind:open={unmountingOpen}>
  <Dialog.Content data-testid="unmounting-dialog">
    <Dialog.Header>
      <Dialog.Title>Unmounting trigger dialog</Dialog.Title>
    </Dialog.Header>
    <button
      type="button"
      data-testid="remove-ancestor-trigger-and-close"
      onclick={() => {
        showAncestorButton = false;
        unmountingOpen = false;
      }}
    >
      Delete & close
    </button>
  </Dialog.Content>
</Dialog.Root>

<Dialog.Root bind:open={mainFallbackOpen}>
  <Dialog.Content data-testid="main-fallback-dialog">
    <Dialog.Header>
      <Dialog.Title>Main fallback dialog</Dialog.Title>
    </Dialog.Header>
    <button
      type="button"
      data-testid="remove-main-trigger-and-close"
      onclick={() => {
        showMainOnlyButton = false;
        mainFallbackOpen = false;
      }}
    >
      Remove & close
    </button>
  </Dialog.Content>
</Dialog.Root>

<Dialog.Root bind:open={disabledFallbackOpen}>
  <Dialog.Content data-testid="disabled-fallback-dialog">
    <Dialog.Header>
      <Dialog.Title>Disabled trigger dialog</Dialog.Title>
    </Dialog.Header>
    <button
      type="button"
      data-testid="disable-trigger-and-close"
      onclick={() => {
        triggerDisabled = true;
        disabledFallbackOpen = false;
      }}
    >
      Disable & close
    </button>
  </Dialog.Content>
</Dialog.Root>

<Dialog.Root bind:open={hiddenFallbackOpen}>
  <Dialog.Content data-testid="hidden-fallback-dialog">
    <Dialog.Header>
      <Dialog.Title>Hidden trigger dialog</Dialog.Title>
    </Dialog.Header>
    <button
      type="button"
      data-testid="hide-trigger-and-close"
      onclick={() => {
        triggerAriaHidden = true;
        hiddenFallbackOpen = false;
      }}
    >
      Hide & close
    </button>
  </Dialog.Content>
</Dialog.Root>

<Dialog.Root bind:open={parentWithConfirmOpen}>
  <Dialog.Content data-testid="parent-with-confirm-dialog">
    <Dialog.Header>
      <Dialog.Title>Parent dialog</Dialog.Title>
    </Dialog.Header>
    <ActionMenu title="Parent actions" actions={nestedMenuActions}>
      {#snippet trigger(props: Record<string, unknown>)}
        <button {...props} type="button" data-testid="parent-menu-trigger">Parent actions</button>
      {/snippet}
    </ActionMenu>
  </Dialog.Content>
</Dialog.Root>

<ConfirmDialog
  bind:open={nestedConfirmOpen}
  title="Delete item?"
  description="Closes both dialogs in one tick"
  confirmLabel="Delete"
  destructive
  onConfirm={() => {
    parentWithConfirmOpen = false;
  }}
/>
