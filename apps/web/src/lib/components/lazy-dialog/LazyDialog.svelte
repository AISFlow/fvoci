<!--
  Loads a dialog's module on its first opening (`open === true`) and keeps it
  mounted once arrived so close transitions, `closeOnBack` history cleanup, and
  `onCloseAutoFocus` focus restoration work identically to a static import.
  If the network drops before the module arrives, shows a small retry/close dialog.
-->
<script module lang="ts">
  import { isRoutedDialogSurface } from '$lib/layout/dialog-focus.svelte.ts';

  interface PendingEntry {
    id: symbol;
    backEntry: boolean;
  }

  const pendingStack: PendingEntry[] = [];
  const OPEN_MODAL_SELECTOR =
    '[role="dialog"]:not([hidden], [data-state="closed"]), [role="alertdialog"]:not([hidden], [data-state="closed"])';

  function isTopPending(id: symbol, backEntry: boolean): boolean {
    if (backEntry) {
      for (let i = pendingStack.length - 1; i >= 0; i -= 1) {
        if (pendingStack[i]?.backEntry) return pendingStack[i]?.id === id;
      }
      return false;
    }
    if (pendingStack.some((entry) => entry.backEntry)) return false;
    return pendingStack.at(-1)?.id === id;
  }

  function detectNewerOpenModal(
    modals: readonly Element[],
    preExistingModals: ReadonlySet<Element>,
    backEntry: boolean,
  ): boolean {
    if (!backEntry) {
      return modals.some((modal) => !preExistingModals.has(modal) || !isRoutedDialogSurface(modal));
    }
    return modals.some((modal) => !preExistingModals.has(modal) && !isRoutedDialogSurface(modal));
  }
</script>

<script lang="ts" generics="T">
  import { untrack, type Snippet } from 'svelte';

  import { reloadForNewVersion, staleBuild, type LazyChunk } from '$lib/chunk-reload.svelte.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { isComposing } from '$lib/keys.ts';
  import { overlayOpen, provideLazyCloseOnBack } from '$lib/layout/back.svelte.ts';
  import { provideLazyDialogOpener } from '$lib/layout/dialog-focus.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';

  interface Props {
    chunk: LazyChunk<T>;
    open: boolean;
    /** False when the open state already has its own route entry (e.g. a board card URL). */
    backEntry?: boolean;
    children: Snippet<[T]>;
  }

  let { chunk, open = $bindable(), backEntry = true, children }: Props = $props();

  const instanceId = Symbol('lazy-dialog');
  const isPending = $derived(open && chunk.value === undefined && !chunk.failed);
  let preExistingModals = new Set<Element>();

  provideLazyDialogOpener(
    () => open,
    () => !backEntry,
  );

  $effect.pre(() => {
    const current = chunk;
    if (open) {
      untrack(() => {
        current.ensure();
      });
    }
  });

  $effect.pre(() => {
    if (!isPending) return;
    const entry: PendingEntry = { id: instanceId, backEntry };
    pendingStack.push(entry);
    preExistingModals = new Set(document.querySelectorAll(OPEN_MODAL_SELECTOR));
    return () => {
      const idx = pendingStack.lastIndexOf(entry);
      if (idx !== -1) pendingStack.splice(idx, 1);
      preExistingModals = new Set();
    };
  });

  provideLazyCloseOnBack(
    () => backEntry && open,
    () => chunk.value !== undefined,
    () => {
      open = false;
    },
  );

  function hasNewerOpenModal(): boolean {
    return detectNewerOpenModal(
      Array.from(document.querySelectorAll(OPEN_MODAL_SELECTOR)),
      preExistingModals,
      backEntry,
    );
  }

  /** Cancels the topmost pending lazy dialog immediately on Escape before its chunk resolves. */
  function onPendingKeydown(event: KeyboardEvent): void {
    if (
      !isPending ||
      event.key !== 'Escape' ||
      event.defaultPrevented ||
      isComposing(event) ||
      !isTopPending(instanceId, backEntry) ||
      (!backEntry && overlayOpen()) ||
      hasNewerOpenModal()
    ) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    open = false;
  }
</script>

<svelte:window onkeydowncapture={onPendingKeydown} />

{#if chunk.value}
  {@render children(chunk.value)}
{:else if open && chunk.failed}
  <Dialog.Root bind:open>
    <Dialog.Content class="max-w-sm" showCloseButton={false} data-testid="lazy-dialog-fallback">
      <Dialog.Header>
        <Dialog.Title>
          {staleBuild.detected ? m.app_new_version() : m.app_problem_load()}
        </Dialog.Title>
      </Dialog.Header>
      <Dialog.Footer>
        <Button
          variant="outline"
          class="roomy:min-h-touch"
          onclick={() => {
            open = false;
          }}
        >
          {m.ui_close()}
        </Button>
        <Button
          class={['roomy:min-h-touch', !staleBuild.detected && chunk.loading && 'opacity-60']}
          aria-busy={!staleBuild.detected && chunk.loading ? true : undefined}
          aria-disabled={!staleBuild.detected && chunk.loading ? true : undefined}
          onclick={() => {
            if (staleBuild.detected) void reloadForNewVersion();
            else chunk.retry();
          }}
        >
          {staleBuild.detected ? m.app_reload() : m.app_retry()}
        </Button>
      </Dialog.Footer>
    </Dialog.Content>
  </Dialog.Root>
{/if}
