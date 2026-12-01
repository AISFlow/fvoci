<!--
  Loads a dialog's module on its first opening (`open === true`) and keeps it
  mounted once arrived so close transitions, `closeOnBack` history cleanup, and
  `onCloseAutoFocus` focus restoration work identically to a static import.
  If the network drops before the module arrives, shows a small retry/close dialog.
-->
<script lang="ts" generics="T">
  import { untrack, type Snippet } from 'svelte';

  import { reloadForNewVersion, staleBuild, type LazyChunk } from '$lib/chunk-reload.svelte.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { provideLazyCloseOnBack } from '$lib/layout/back.svelte.ts';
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

  provideLazyDialogOpener(() => open);

  $effect.pre(() => {
    const current = chunk;
    if (open) {
      untrack(() => {
        current.ensure();
      });
    }
  });

  provideLazyCloseOnBack(
    () => backEntry && open,
    () => chunk.value !== undefined,
    () => {
      open = false;
    },
  );
</script>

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
