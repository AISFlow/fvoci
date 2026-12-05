<!--
  Imports a `.hwp`, `.hwpx`, or `.docx` document file directly into a new
  editable wiki page (at the top of the wiki or beneath a chosen parent page).
  Loaded lazily on first open via `LazyDialog` so initial boot stays +0 B.
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { PAGE_TITLE_MAX, pageRows } from '$lib/logic/page-tree.ts';
  import { isBackendError } from '$lib/state/backend.ts';
  import { whileHere } from '$lib/state/here.ts';
  import type { WikiPageDetail } from '$lib/state/wiki-types.ts';
  import type { WikiStore } from '$lib/state/wiki.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  interface Props {
    open: boolean;
    wiki: WikiStore;
    /** Pre-selected parent page identifier (`''` for top of the wiki). */
    initialParentId?: string | undefined;
    /** Called after a page is imported so the caller can unfold ancestors and open it. */
    onImported: (page: WikiPageDetail) => void;
  }

  let { open = $bindable(), wiki, initialParentId = '', onImported }: Props = $props();

  const uid = $props.id();
  // Pure per-open-session token: a new object on every open and `undefined` whenever
  // `open` becomes `false` (including browser Back via `provideLazyCloseOnBack` or wiki
  // switching). Writable `$derived` fields reset immediately on close/reopen even if
  // `open` toggles before `Dialog.Content` finishes unmounting.
  const session = $derived(open ? { parent: untrack(() => initialParentId) } : undefined);
  let activeAttempt = $derived<symbol | undefined>(session ? undefined : undefined);
  let file = $derived<File | undefined>(session ? undefined : undefined);
  let title = $derived(session ? '' : '');
  let parentId = $derived(session ? session.parent : '');
  let errorText = $derived<string | undefined>(session ? undefined : undefined);

  const submitting = $derived(activeAttempt !== undefined);
  const rows = $derived(pageRows(wiki.tree, () => true));
  const canSubmit = $derived(file !== undefined && !submitting);

  function errorMessageOf(error: unknown): string {
    if (!isBackendError(error)) return m.wiki_import_error_generic();
    if (error.status === 422) {
      if (error.reason === 'document_encrypted') return m.wiki_import_error_encrypted();
      if (error.reason === 'document_unsupported') return m.wiki_import_error_unsupported();
      return m.wiki_import_error_unreadable();
    }
    if (error.status === 413) return m.wiki_import_error_too_large();
    if (error.status === 403) return m.wiki_import_error_forbidden();
    if (error.status === 400) {
      if (error.reason === 'page_too_deep') return m.wiki_import_error_too_deep();
      if (error.reason === 'too_many_pages') return m.wiki_import_error_too_many_pages();
      if (error.refusalAt('/parentId')) return m.wiki_import_error_parent();
      if (error.refusalAt('/title')) return m.wiki_import_error_title();
    }
    return m.wiki_import_error_generic();
  }

  function onFileChange(event: Event): void {
    const input = event.currentTarget as HTMLInputElement;
    const picked = input.files?.[0];
    if (picked) {
      const normalized = picked.name.normalize('NFC');
      file =
        normalized === picked.name
          ? picked
          : new File([picked], normalized, {
              type: picked.type,
              lastModified: picked.lastModified,
            });
    } else {
      file = undefined;
    }
    errorText = undefined;
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const chosen = file;
    const currentSession = session;
    if (!chosen || !currentSession || submitting) return;
    const attempt = Symbol('import');
    activeAttempt = attempt;
    errorText = undefined;
    const targetWiki = wiki;
    const trimmedTitle = title.trim().normalize('NFC');
    const chosenParent = parentId;
    try {
      const created = await whileHere(targetWiki.workspace, () =>
        targetWiki.importDocumentPage(chosen, {
          ...(trimmedTitle === '' ? {} : { title: trimmedTitle }),
          ...(chosenParent === '' ? {} : { parentId: chosenParent }),
        }),
      );
      if (
        !created ||
        activeAttempt !== attempt ||
        session !== currentSession ||
        !open ||
        wiki !== targetWiki
      ) {
        return;
      }
      open = false;
      onImported(created);
    } catch (error) {
      if (activeAttempt !== attempt || session !== currentSession || !open || wiki !== targetWiki) {
        return;
      }
      if (isBackendError(error) && error.status === 400 && error.refusalAt('/parentId')) {
        parentId = '';
      }
      errorText = errorMessageOf(error);
    } finally {
      if (activeAttempt === attempt) activeAttempt = undefined;
    }
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    class="max-h-[calc(100dvh-2rem-var(--safe-top)-var(--safe-bottom)-var(--keyboard))] overflow-y-auto"
    data-testid="import-document-dialog"
    showCloseButton={!submitting}
    onEscapeKeydown={(event: KeyboardEvent) => {
      if (submitting) event.preventDefault();
    }}
    onInteractOutside={(event: Event) => {
      if (submitting) event.preventDefault();
    }}
  >
    <form class="grid min-h-0 gap-4" onsubmit={(event: SubmitEvent) => void submit(event)}>
      <Dialog.Header>
        <Dialog.Title>{m.wiki_import_title()}</Dialog.Title>
        <Dialog.Description>{m.wiki_import_description()}</Dialog.Description>
      </Dialog.Header>

      <div class="grid gap-3">
        <div class="grid gap-1.5">
          <Label for="{uid}-file">{m.wiki_import_file_label()}</Label>
          <input
            id="{uid}-file"
            type="file"
            accept=".hwp,.hwpx,.docx"
            disabled={submitting}
            data-testid="import-document-file"
            class="block w-full cursor-pointer rounded-md border border-input bg-background px-3 py-2 text-base text-foreground file:mr-3 file:rounded-sm file:border-0 file:bg-muted file:px-2.5 file:py-1 file:text-xs file:font-medium file:text-foreground hover:file:bg-accent disabled:cursor-not-allowed disabled:opacity-50 fine:md:text-sm roomy:min-h-touch"
            onchange={onFileChange}
            {@attach (input: HTMLInputElement) => {
              if (session) input.value = '';
            }}
          />
        </div>

        <div class="grid gap-1.5">
          <Label for="{uid}-title">{m.wiki_import_title_label()}</Label>
          <Input
            id="{uid}-title"
            type="text"
            bind:value={title}
            maxlength={PAGE_TITLE_MAX}
            disabled={submitting}
            placeholder={m.wiki_import_title_placeholder()}
            data-testid="import-document-title"
            oninput={() => {
              errorText = undefined;
            }}
          />
        </div>

        <div class="grid min-w-0 gap-1.5">
          <Label for="{uid}-parent">{m.wiki_import_parent_label()}</Label>
          <select
            id="{uid}-parent"
            bind:value={parentId}
            disabled={submitting}
            data-testid="import-document-parent"
            class="h-9 w-full max-w-full min-w-0 rounded-lg border border-input-border bg-transparent pr-8 pl-2.5 text-base text-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30 fine:md:text-sm roomy:min-h-touch"
            onchange={() => {
              errorText = undefined;
            }}
          >
            <option value="">{m.wiki_move_top()}</option>
            {#each rows as row (row.page.id)}
              {@const indent = '\u00A0\u00A0'.repeat(row.depth)}
              <option value={row.page.id}>
                {indent}{row.page.title || m.wiki_page_untitled()}
              </option>
            {/each}
          </select>
        </div>

        {#if errorText}
          <p
            id="{uid}-error"
            role="alert"
            data-testid="import-document-error"
            class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm text-destructive"
          >
            {errorText}
          </p>
        {/if}
      </div>

      <Dialog.Footer>
        <Button
          type="button"
          variant="outline"
          disabled={submitting}
          onclick={() => {
            open = false;
          }}
        >
          {m.shared_cancel()}
        </Button>
        <Button type="submit" disabled={!canSubmit} data-testid="import-document-submit">
          {submitting ? m.wiki_import_submitting() : m.wiki_import_submit()}
        </Button>
      </Dialog.Footer>
    </form>
  </Dialog.Content>
</Dialog.Root>
