<!--
  "Open document": the files of the container of the document shown that the
  studio edits (Word, Hangul, Markdown and text), newest first, read from the
  server when the dialog opens; no Hangul document where the server opens
  none (`hangul.ts`). One picked opens in a tab of its own, or goes to its
  tab where it is open.
-->
<script lang="ts">
  import FileTextIcon from '@lucide/svelte/icons/file-text';
  import { untrack } from 'svelte';

  import { hangulAllowed } from '$lib/file-viewer/hangul.ts';
  import { studioOffers } from '$lib/file-viewer/studio.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { humanFileSize } from '$lib/logic/format.ts';
  import type { ListedFile } from '$lib/state/file-versions.ts';
  import * as Dialog from '$lib/ui/dialog/index.js';

  interface Props {
    open: boolean;
    containerTitle: string;
    /** The container's files; rejects when they cannot be read. */
    readFiles: () => Promise<ListedFile[]>;
    onPick: (file: ListedFile) => void;
  }

  let { open = $bindable(), containerTitle, readFiles, onPick }: Props = $props();

  let files = $state.raw<ListedFile[]>();
  let failed = $state(false);
  let asked = 0;

  async function read(): Promise<void> {
    const turn = ++asked;
    files = undefined;
    failed = false;
    try {
      const [listed, hangul] = await Promise.all([readFiles(), hangulAllowed()]);
      if (turn !== asked) return;
      files = listed.filter((file) => studioOffers(file.name, hangul)).reverse();
    } catch {
      if (turn === asked) failed = true;
    }
  }

  // Read again each time the dialog opens: files come and go.
  $effect(() => {
    if (open) untrack(() => void read());
  });
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    class="max-h-[min(40rem,calc(100dvh-2rem-var(--safe-top)-var(--safe-bottom)-var(--keyboard)))] gap-3 overflow-hidden sm:max-w-md"
    data-testid="studio-open-picker"
  >
    <Dialog.Header>
      <Dialog.Title>{m.documentStudio_open_title()}</Dialog.Title>
      <Dialog.Description>
        {m.documentStudio_open_description({ container: containerTitle })}
      </Dialog.Description>
    </Dialog.Header>
    <div class="-mx-2 min-h-0 overflow-y-auto">
      {#if failed}
        <p class="px-2 text-sm text-destructive" role="alert">{m.documentStudio_open_failed()}</p>
      {:else if !files}
        <p class="px-2 text-sm text-muted-foreground" role="status">{m.app_loading()}</p>
      {:else if files.length === 0}
        <p class="px-2 text-sm text-muted-foreground">{m.documentStudio_open_none()}</p>
      {:else}
        <ul class="flex flex-col">
          {#each files as file (file.fileId)}
            <li>
              <button
                type="button"
                class="flex min-h-10 w-full items-center gap-2 rounded-md px-2 text-start text-sm hover:bg-accent focus-visible:bg-accent focus-visible:outline-none roomy:min-h-touch"
                data-testid="studio-open-file"
                onclick={() => {
                  open = false;
                  onPick(file);
                }}
              >
                <FileTextIcon class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                <span class="min-w-0 flex-1 truncate">{file.name}</span>
                <span class="shrink-0 text-xs text-muted-foreground tabular-nums">
                  {humanFileSize(file.size)}
                </span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  </Dialog.Content>
</Dialog.Root>
