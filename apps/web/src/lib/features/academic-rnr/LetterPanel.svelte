<!--
  The studio's letter tab: the particulars the response letter opens with
  (the journal, the manuscript's id and title, the round, a note to the
  editor) and its language, then the letter of the board's R&R items in
  their order, saved as LaTeX, Word, Hangul or Markdown, or its Markdown
  copied. Each item's comment, response and changes are read from its body
  (as last read); an item without a response says so in the letter.
-->
<script lang="ts">
  import CopyIcon from '@lucide/svelte/icons/copy';
  import DownloadIcon from '@lucide/svelte/icons/download';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import type { RnrEntry } from './coverage.ts';
  import { letterOf, ROUNDS, type LetterLanguage, type Round } from './export/letter.ts';
  import { FIELD } from './fields.ts';
  import { copyText, LETTER_FILES, letterMarkdown, saveLetter, type LetterFile } from './output.ts';
  import type { RnrStudio } from './studio.svelte.ts';

  interface Props {
    studio: RnrStudio;
    entries: readonly RnrEntry[];
    onSaid: (text: string) => void;
  }

  let { studio, entries, onSaid }: Props = $props();

  const uid = $props.id();
  const letter = $derived(letterOf(entries, studio.meta));
  const unread = $derived(entries.filter((entry) => !entry.read).length);

  const FILES: Record<LetterFile, () => string> = {
    tex: m.rnr_letter_tex,
    docx: m.rnr_letter_docx,
    hwpx: m.rnr_letter_hwpx,
    md: m.rnr_letter_md,
  };

  const ROUND_NAMES: Record<Round, () => string> = {
    1: m.rnr_round_1,
    2: m.rnr_round_2,
    3: m.rnr_round_3,
    4: m.rnr_round_4,
  };

  function save(kind: LetterFile): void {
    onSaid(m.rnr_letter_saved({ name: saveLetter(kind, letter) }));
  }

  async function copy(): Promise<void> {
    const copied = await copyText(letterMarkdown(letter));
    onSaid(copied ? m.rnr_letter_copied() : m.rnr_letter_copy_failed());
  }
</script>

<div class="grid min-w-0 gap-4">
  <div class="grid min-w-0 gap-3 sm:grid-cols-2">
    <div class="grid gap-1.5">
      <Label for="{uid}-journal">{m.rnr_meta_journal()}</Label>
      <Input
        id="{uid}-journal"
        bind:value={studio.meta.journal}
        maxlength={200}
        autocomplete="off"
        class="text-base roomy:h-touch"
        data-testid="rnr-meta-journal"
      />
    </div>
    <div class="grid gap-1.5">
      <Label for="{uid}-id">{m.rnr_meta_manuscript_id()}</Label>
      <Input
        id="{uid}-id"
        bind:value={studio.meta.manuscriptId}
        maxlength={100}
        autocomplete="off"
        class="text-base roomy:h-touch"
        data-testid="rnr-meta-id"
      />
    </div>
    <div class="grid gap-1.5 sm:col-span-2">
      <Label for="{uid}-title">{m.rnr_meta_manuscript_title()}</Label>
      <Input
        id="{uid}-title"
        bind:value={studio.meta.manuscriptTitle}
        maxlength={500}
        autocomplete="off"
        class="text-base roomy:h-touch"
        data-testid="rnr-meta-title"
      />
    </div>
    <div class="grid gap-1.5">
      <Label for="{uid}-round">{m.rnr_meta_round()}</Label>
      <select
        id="{uid}-round"
        class={FIELD}
        bind:value={
          () => String(studio.meta.round),
          (value: string) => (studio.meta.round = Number(value) as Round)
        }
        data-testid="rnr-meta-round"
      >
        {#each ROUNDS as round (round)}
          <option value={String(round)}>{ROUND_NAMES[round]()}</option>
        {/each}
      </select>
    </div>
    <div class="grid gap-1.5">
      <Label for="{uid}-language">{m.rnr_meta_language()}</Label>
      <select
        id="{uid}-language"
        class={FIELD}
        bind:value={
          () => studio.meta.language, (value: LetterLanguage) => (studio.meta.language = value)
        }
        data-testid="rnr-meta-language"
      >
        <option value="ko">{m.rnr_language_ko()}</option>
        <option value="en">{m.rnr_language_en()}</option>
      </select>
    </div>
    <div class="grid gap-1.5 sm:col-span-2">
      <Label for="{uid}-opening">{m.rnr_meta_opening()}</Label>
      <Textarea
        id="{uid}-opening"
        bind:value={studio.meta.opening}
        rows={3}
        maxlength={5000}
        class="max-h-40"
        placeholder={m.rnr_meta_opening_placeholder()}
        data-testid="rnr-meta-opening"
      />
    </div>
  </div>

  {#if entries.length === 0}
    <p class="text-sm text-muted-foreground">{m.rnr_matrix_empty()}</p>
  {:else}
    <p class="text-sm text-muted-foreground" data-testid="rnr-letter-summary">
      {m.rnr_letter_summary({ count: entries.length })}
    </p>
    {#if unread > 0}
      <p class="text-sm text-muted-foreground">{m.rnr_letter_unread({ count: unread })}</p>
    {/if}
    <div class="flex flex-wrap gap-2">
      {#each LETTER_FILES as kind (kind)}
        <Button
          variant={kind === 'tex' ? 'default' : 'outline'}
          class="roomy:min-h-touch"
          data-testid="rnr-save-{kind}"
          onclick={() => {
            save(kind);
          }}
        >
          <DownloadIcon />
          {FILES[kind]()}
        </Button>
      {/each}
      <Button
        variant="ghost"
        class="roomy:min-h-touch"
        data-testid="rnr-copy-md"
        onclick={() => void copy()}
      >
        <CopyIcon />
        {m.rnr_letter_copy()}
      </Button>
    </div>
  {/if}
</div>
