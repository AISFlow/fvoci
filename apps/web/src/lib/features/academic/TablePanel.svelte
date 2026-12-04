<!--
  The studio's table tab: what to build (TableOptions), from which variables
  or models, the table as it will print, and where it goes: into the body
  the studio was opened from, as LaTeX on the clipboard, or as a `.tex`,
  `.docx` or `.hwpx` file, the codebook's table after it when asked.
-->
<script lang="ts">
  import type { Editor } from '@tiptap/core';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  import ModelsEditor from './ModelsEditor.svelte';
  import TableOptions from './TableOptions.svelte';
  import TablePreview from './TablePreview.svelte';
  import VariablePicker from './VariablePicker.svelte';
  import { tableMarkdown } from './export/markdown.ts';
  import {
    BODY_TABLE_LIMITS,
    canWriteNow,
    fitsInBody,
    insertMarkdown,
    type Inserted,
  } from './insert.ts';
  import { copyText, saveTables, tablesLatex, type FileKind } from './output.ts';
  import type { StudioState } from './studio.svelte.ts';
  import { exportedTables, studioNumbers, studioTable } from './table-words.ts';

  interface Props {
    studio: StudioState;
    /** The editor of the body now: made anew when its room is joined again. */
    editor: Editor | undefined;
    /** Says what came of an action, in the studio's status line. */
    onSaid: (text: string) => void;
  }

  let { studio, editor, onSaid }: Props = $props();

  // Apart, so that writing the table again (a caption, the decimals) reckons nothing again.
  const numbers = $derived(studioNumbers(studio));
  const built = $derived(studioTable(studio, numbers));
  const tables = $derived(built ? exportedTables(studio, built.table) : []);

  const FILES: { kind: FileKind; label: () => string }[] = [
    { kind: 'docx', label: m.academic_download_docx },
    { kind: 'hwpx', label: m.academic_download_hwpx },
    { kind: 'tex', label: m.academic_download_tex },
  ];

  const SAID: Record<Inserted, () => string> = {
    inserted: m.academic_inserted,
    'too-large': m.academic_too_large_to_insert_table,
    'not-writable': m.academic_not_inserted,
  };

  function insert(): void {
    if (!tables.every(fitsInBody)) {
      onSaid(m.academic_too_large_for_body(BODY_TABLE_LIMITS));
      return;
    }
    onSaid(SAID[insertMarkdown(editor, tables.map(tableMarkdown).join('\n\n'))]());
  }

  async function copyLatex(): Promise<void> {
    onSaid((await copyText(tablesLatex(tables))) ? m.academic_copied() : m.academic_copy_failed());
  }
</script>

<div class="grid min-w-0 gap-4">
  {#if !studio.raw}
    <p class="text-sm text-muted-foreground">{m.academic_table_needs_data()}</p>
  {:else}
    <TableOptions {studio} />
    {#if studio.kind === 'regression'}
      <ModelsEditor {studio} failed={built?.failed ?? []} />
    {:else}
      <VariablePicker {studio} />
    {/if}

    {#if built}
      <section class="grid min-w-0 gap-2" aria-label={m.academic_preview()}>
        <TablePreview table={built.table} />
      </section>
      <label class="flex items-center gap-2 text-sm roomy:min-h-touch">
        <input type="checkbox" class="size-4 accent-primary" bind:checked={studio.withCodebook} />
        {m.academic_with_codebook()}
      </label>
      <div class="flex flex-wrap gap-2" data-testid="academic-table-actions">
        <Button class="roomy:min-h-touch" disabled={!canWriteNow(editor)} onclick={insert}>
          {m.academic_insert_table()}
        </Button>
        <Button variant="secondary" class="roomy:min-h-touch" onclick={() => void copyLatex()}>
          {m.academic_copy_latex()}
        </Button>
        {#each FILES as file (file.kind)}
          <Button
            variant="outline"
            class="roomy:min-h-touch"
            onclick={() => {
              onSaid(m.academic_downloaded({ name: saveTables(file.kind, tables) }));
            }}
          >
            {file.label()}
          </Button>
        {/each}
      </div>
    {:else if numbers?.kind === 'too-large'}
      <p role="alert" class="text-sm text-destructive" data-testid="academic-reg-too-large">
        {m.academic_reg_too_large()}
      </p>
    {:else if studio.kind === 'regression'}
      <p class="text-sm text-muted-foreground">{m.academic_reg_none()}</p>
    {/if}
  {/if}
</div>
