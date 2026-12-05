<!--
  The studio's first tab: a decision letter read from a file (`.txt`,
  `.md`, `.docx`, `.hwpx`, up to 8 MiB), pasted, or the sample; the items
  it gave, to correct (ItemRow.svelte); and the button that adds them to
  the board as cards, in one step of the history. Codes go on from those
  the board has: a second letter's items do not take the first one's.
  The file field is a plain one, cleared at once, so the same file can be
  chosen again. The pasted letter is the studio's (`studio.text`), kept by
  board; while the items are being added, nothing of the import changes.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { BoardStore } from '$lib/state/board.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import { Label } from '$lib/ui/label/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import type { RnrEntry } from './coverage.ts';
  import { FILE_FIELD } from './fields.ts';
  import ItemRow from './ItemRow.svelte';
  import { RNR_BATCH_LIMIT } from './materialize.ts';
  import { numbered, type ItemPatch } from './model.ts';
  import { LETTER_ACCEPT, type LetterFileProblem } from './parse/letter-file.ts';
  import type { RnrStudio } from './studio.svelte.ts';

  interface Props {
    studio: RnrStudio;
    board: BoardStore;
    /** The board's R&R items now: the codes the new ones go on from. */
    entries: readonly RnrEntry[];
    onSaid: (text: string) => void;
  }

  let { studio, board, entries, onSaid }: Props = $props();

  const uid = $props.id();

  const FILE_PROBLEMS: Record<LetterFileProblem, () => string> = {
    'too-large': m.rnr_file_too_large,
    'unknown-kind': m.rnr_file_unknown,
    unreadable: m.rnr_file_unreadable,
  };

  const items = $derived(
    numbered(
      studio.items,
      entries.map((entry) => entry.code),
    ),
  );
  const tooMany = $derived(items.length > RNR_BATCH_LIMIT);

  function chooseFile(event: Event & { currentTarget: HTMLInputElement }): void {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = '';
    if (file) void studio.readFile(file);
  }

  const PROBLEMS = {
    'read-only': m.rnr_materialize_read_only,
    'no-schema': m.rnr_materialize_no_schema,
    'too-many': () => m.rnr_materialize_limit({ limit: RNR_BATCH_LIMIT }),
    failed: m.rnr_materialize_failed,
  } as const;

  async function add(): Promise<void> {
    const target = studio;
    const asked = items;
    const made = await target.add(board, asked);
    // Said only where it was asked: not to another board's studio opened meanwhile.
    if (!made || target !== studio) return;
    if (!made.ok) onSaid(PROBLEMS[made.problem]());
    else if (made.count < asked.length) {
      onSaid(m.rnr_materialized_partly({ count: made.count, rest: asked.length - made.count }));
    } else onSaid(m.rnr_materialized({ count: made.count }));
  }
</script>

<div class="grid min-w-0 gap-4">
  <div class="grid gap-1.5">
    <Label for="{uid}-file">{m.rnr_import_file()}</Label>
    <input
      id="{uid}-file"
      type="file"
      accept={LETTER_ACCEPT}
      class={FILE_FIELD}
      disabled={studio.adding}
      data-testid="rnr-file"
      onchange={chooseFile}
    />
  </div>

  <div class="grid gap-1.5">
    <Label for="{uid}-paste">{m.rnr_import_paste()}</Label>
    <Textarea
      id="{uid}-paste"
      bind:value={studio.text}
      disabled={studio.adding}
      rows={4}
      class="max-h-40"
      placeholder={m.rnr_import_paste_placeholder()}
      data-testid="rnr-paste"
    />
    <div class="flex flex-wrap gap-2">
      <Button
        variant="secondary"
        class="roomy:min-h-touch"
        disabled={studio.adding || studio.text.trim() === ''}
        onclick={() => {
          studio.read(studio.text);
        }}
      >
        {m.rnr_import_read()}
      </Button>
      <Button
        variant="outline"
        class="roomy:min-h-touch"
        disabled={studio.adding}
        onclick={() => {
          studio.useSample();
        }}
      >
        {m.rnr_import_sample()}
      </Button>
      {#if studio.items.length > 0}
        <Button
          variant="ghost"
          class="roomy:min-h-touch"
          disabled={studio.adding}
          onclick={() => {
            studio.clear();
          }}
        >
          {m.rnr_import_clear()}
        </Button>
      {/if}
    </div>
  </div>

  {#if studio.fileProblem}
    <p role="alert" class="text-sm text-destructive">{FILE_PROBLEMS[studio.fileProblem]()}</p>
  {:else if studio.nothing}
    <p role="alert" class="text-sm text-destructive">{m.rnr_import_nothing()}</p>
  {/if}
  {#if studio.cut}
    <p role="alert" class="text-sm text-destructive">{m.rnr_import_cut()}</p>
  {/if}

  {#if items.length > 0}
    <p class="text-sm text-muted-foreground" data-testid="rnr-import-summary">
      {m.rnr_import_summary({ count: items.length, skipped: studio.passedOver })}
    </p>
    <ol class="grid min-w-0 gap-2" data-testid="rnr-items">
      {#each items as item, at (item.key)}
        <ItemRow
          {item}
          disabled={studio.adding}
          canMerge={at > 0 && items[at - 1]?.source === item.source}
          onChange={(patch: ItemPatch) => {
            studio.change(item.key, patch);
          }}
          onMerge={() => {
            studio.merge(item.key);
          }}
          onSplit={() => {
            studio.split(item.key);
          }}
          onDrop={() => {
            studio.drop(item.key);
          }}
        />
      {/each}
    </ol>
    {#if tooMany}
      <p role="alert" class="text-sm text-destructive">
        {m.rnr_materialize_limit({ limit: RNR_BATCH_LIMIT })}
      </p>
    {/if}
    {#if !board.canEdit}
      <p class="text-sm text-muted-foreground">{m.rnr_materialize_read_only()}</p>
    {/if}
    <Button
      class="justify-self-start roomy:min-h-touch"
      disabled={studio.adding || tooMany || !board.canEdit}
      data-testid="rnr-materialize"
      onclick={() => void add()}
    >
      {m.rnr_materialize({ count: items.length })}
    </Button>
  {/if}
</div>
