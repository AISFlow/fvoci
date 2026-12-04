<!--
  The studio's citation tab: references read from `.bib` or `.ris` files (at
  most 2 MB each, read in the order chosen, into the body they were chosen
  for) or pasted entries, the style (APA 7th or KCI), the references chosen
  for a citation, which goes into the body at the caret, and the reference
  list of everything loaded, which goes in as paragraphs under a heading,
  each address a link to itself.
-->
<script lang="ts">
  import type { Editor } from '@tiptap/core';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Label } from '$lib/ui/label/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import { BIB_LIMITS } from './cite/bibtex.ts';
  import { bibliography, bibliographyBlocks, inlineCitation, yearLabels } from './cite/format.ts';
  import { fullName } from './cite/reference.ts';
  import { FILE_FIELD } from './file-field.ts';
  import { canWriteNow, insertBlocks, insertText, type Inserted } from './insert.ts';
  import type { StudioState } from './studio.svelte.ts';

  interface Props {
    studio: StudioState;
    editor: Editor | undefined;
    onSaid: (text: string) => void;
  }

  let { studio, editor, onSaid }: Props = $props();

  const uid = $props.id();
  let pasted = $state('');
  /** What went wrong reading the files chosen last; empty when nothing did. */
  let fileProblem = $state('');
  /** The files chosen last: what an earlier choice reads after it is not loaded. */
  let reading = 0;
  const field =
    'h-9 w-full rounded-md border border-input-border bg-background px-3 text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 fine:md:text-sm roomy:min-h-touch';

  const labels = $derived(yearLabels(studio.references));
  const citation = $derived(inlineCitation(studio.chosenReferences, studio.style, labels));
  const list = $derived(bibliography(studio.references, studio.style));

  async function chooseFile(event: Event & { currentTarget: HTMLInputElement }): Promise<void> {
    const input = event.currentTarget;
    const files = [...(input.files ?? [])];
    input.value = '';
    // The body they were chosen for, whichever the studio shows when they are read.
    const target = studio;
    reading += 1;
    const ticket = reading;
    fileProblem = '';
    if (files.some((file) => file.size > BIB_LIMITS.bytes)) {
      fileProblem = m.academic_cite_too_large();
      return;
    }
    try {
      const texts = await Promise.all(files.map((file) => file.text()));
      if (ticket !== reading) return;
      for (const text of texts) target.loadReferences(text);
    } catch {
      if (ticket === reading) fileProblem = m.academic_data_unreadable();
    }
  }

  /**
   * Adds the references pasted, which are what the files chosen before them no longer have a say
   * over, whether or not the paste held any: a file still being read would otherwise add its
   * references over them (or a refusal of it come after), and a refusal of an earlier one would
   * stand over what the paste says. The text is kept where none was found, to be mended.
   */
  function addPasted(): void {
    reading += 1;
    fileProblem = '';
    if (studio.loadReferences(pasted) > 0) pasted = '';
  }

  const SAID: Record<Inserted, () => string> = {
    inserted: m.academic_inserted,
    'too-large': m.academic_too_large_to_insert,
    'not-writable': m.academic_not_inserted,
  };

  function insertList(): void {
    onSaid(SAID[insertBlocks(editor, bibliographyBlocks(m.academic_cite_heading(), list))]());
  }
</script>

<div class="grid min-w-0 gap-4">
  <div class="grid gap-1.5">
    <Label for="{uid}-file">{m.academic_cite_file()}</Label>
    <input
      id="{uid}-file"
      type="file"
      multiple
      accept=".bib,.ris,.txt"
      class={FILE_FIELD}
      data-testid="academic-cite-file"
      onchange={(event) => void chooseFile(event)}
    />
  </div>
  <div class="grid gap-1.5">
    <Label for="{uid}-paste">{m.academic_cite_paste()}</Label>
    <Textarea
      id="{uid}-paste"
      bind:value={pasted}
      rows={4}
      class="max-h-40 font-mono"
      placeholder={m.academic_cite_paste_placeholder()}
      data-testid="academic-cite-paste"
    />
    <Button
      variant="secondary"
      class="justify-self-start roomy:min-h-touch"
      disabled={pasted.trim() === ''}
      onclick={addPasted}
    >
      {m.academic_cite_load()}
    </Button>
  </div>
  {#if fileProblem}
    <p role="alert" class="text-sm text-destructive">{fileProblem}</p>
  {:else if studio.citeProblem}
    <p role="alert" class="text-sm text-destructive">{m.academic_cite_none()}</p>
  {/if}

  {#if studio.references.length === 0}
    <p class="text-sm text-muted-foreground">{m.academic_cite_empty()}</p>
  {:else}
    <div class="grid gap-1.5 sm:max-w-sm">
      <Label for="{uid}-style">{m.academic_cite_style()}</Label>
      <select
        id="{uid}-style"
        class={field}
        bind:value={studio.style}
        data-testid="academic-cite-style"
      >
        <option value="apa">{m.academic_style_apa()}</option>
        <option value="kci">{m.academic_style_kci()}</option>
      </select>
    </div>
    <fieldset class="grid min-w-0 gap-1" data-testid="academic-references">
      <legend class="mb-1 text-sm font-medium">
        {m.academic_cite_choose({ count: studio.references.length })}
      </legend>
      {#each studio.references as reference (reference.key)}
        <label class="flex min-w-0 items-start gap-2 text-sm roomy:min-h-touch">
          <input
            type="checkbox"
            class="mt-0.5 size-4 shrink-0 accent-primary"
            checked={studio.chosen.includes(reference.key)}
            onchange={(event: Event & { currentTarget: HTMLInputElement }) => {
              studio.toggleReference(reference.key, event.currentTarget.checked);
            }}
          />
          <span class="min-w-0 break-words">
            {reference.authors.map(fullName).join(', ') || reference.title}
            ({labels.get(reference.key) || reference.year}) — {reference.title}
          </span>
        </label>
      {/each}
    </fieldset>
    <div class="grid gap-1.5">
      <p class="text-sm font-medium">{m.academic_cite_inline()}</p>
      <p
        class="min-h-6 rounded-md bg-muted px-2 py-1 text-sm break-words"
        data-testid="academic-citation"
      >
        {citation}
      </p>
      <Button
        class="justify-self-start roomy:min-h-touch"
        disabled={citation === '' || !canWriteNow(editor)}
        onclick={() => {
          onSaid(SAID[insertText(editor, citation)]());
        }}
      >
        {m.academic_cite_insert()}
      </Button>
    </div>
    <section class="grid min-w-0 gap-1.5" aria-label={m.academic_cite_list()}>
      <p class="text-sm font-medium">{m.academic_cite_list()}</p>
      <ol class="grid gap-1 text-sm break-words" data-testid="academic-bibliography">
        {#each list as entry, index (index)}
          <li class="hanging">
            {#each entry as segment, at (at)}{#if segment.italic}<em>
                  {segment.text}
                </em>{:else}{segment.text}{/if}{/each}
          </li>
        {/each}
      </ol>
      <Button
        variant="secondary"
        class="justify-self-start roomy:min-h-touch"
        disabled={!canWriteNow(editor)}
        onclick={insertList}
      >
        {m.academic_cite_insert_list()}
      </Button>
    </section>
  {/if}
</div>

<style>
  /* A reference list's hanging indent (scoped, so the boot stylesheet gains nothing). */
  .hanging {
    padding-inline-start: 1.5rem;
    text-indent: -1.5rem;
  }
</style>
