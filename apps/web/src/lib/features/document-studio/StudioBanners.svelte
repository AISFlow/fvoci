<!--
  What the studio says over the document, one line each: a draft to take
  back ("저장되지 않은 임시 본문이 있습니다": 복구 / 버리기); a draft written
  from an older version, not put over the newer one (to be copied, or thrown
  away); a save that met a newer version, or failed; an older version shown
  to be read; and that the reader may not save, or that nothing is kept on
  this device for this file.

  A line's buttons go under its text where the two do not fit side by side
  (a phone), the text keeping the width to be read; lines that are more than
  the room for them scroll in it, leaving the document and its panel theirs.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  import type { StudioDocument } from './studio-document.svelte.ts';

  interface Props {
    doc: StudioDocument;
    /** Whether drafts of this file are kept on this device. */
    keepsDrafts: boolean;
    /** Opens the newest version (asked first where the changes would be lost). */
    onReload: () => void;
  }

  let { doc, keepsDrafts, onReload }: Props = $props();

  let copied = $state<'conflict' | 'stale'>();

  async function copy(text: string, which: 'conflict' | 'stale'): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      copied = which;
    } catch {
      copied = undefined;
    }
  }

  const FAILED = {
    export: m.documentStudio_save_failed_export,
    'too-large': m.documentStudio_save_failed_too_large,
    upload: m.documentStudio_save_failed_upload,
    refused: m.documentStudio_save_failed_refused,
  } as const;
</script>

{#snippet line(kind: 'note' | 'warn', testid: string, text: string, actions?: Snippet)}
  <div
    class={[
      'flex flex-wrap items-center gap-x-3 gap-y-1 border-b px-4 py-2 text-sm',
      kind === 'warn' ? 'bg-destructive/10 text-foreground' : 'bg-accent/50',
    ]}
    role={kind === 'warn' ? 'alert' : 'status'}
    data-testid={testid}
  >
    <p class="text min-w-0">{text}</p>
    {#if actions}<div class="flex shrink-0 flex-wrap gap-2">{@render actions()}</div>{/if}
  </div>
{/snippet}

{#snippet offerActions()}
  <Button
    size="sm"
    class="roomy:min-h-touch"
    data-testid="studio-draft-restore"
    onclick={() => {
      doc.restore();
    }}
  >
    {m.documentStudio_draft_restore()}
  </Button>
  <Button
    variant="outline"
    size="sm"
    class="roomy:min-h-touch"
    data-testid="studio-draft-discard"
    onclick={() => {
      doc.discardOffer();
    }}
  >
    {m.documentStudio_draft_discard()}
  </Button>
{/snippet}

{#snippet staleActions()}
  <Button
    variant="outline"
    size="sm"
    class="roomy:min-h-touch"
    onclick={() => {
      void copy(doc.wholeText(), 'stale');
    }}
  >
    {copied === 'stale' ? m.documentStudio_copied() : m.documentStudio_stale_copy()}
  </Button>
  <Button size="sm" class="roomy:min-h-touch" data-testid="studio-stale-reload" onclick={onReload}>
    {m.documentStudio_stale_reload()}
  </Button>
{/snippet}

{#snippet olderActions()}
  <Button
    variant="outline"
    size="sm"
    class="roomy:min-h-touch"
    data-testid="studio-older-back"
    onclick={() => {
      void doc.showVersion(undefined);
    }}
  >
    {m.documentStudio_older_back()}
  </Button>
{/snippet}

<div class="banners studio-chrome" data-testid="studio-banners">
  {#if doc.older}
    {@render line(
      'note',
      'studio-older',
      m.documentStudio_older({ version: doc.older.version }),
      olderActions,
    )}
  {/if}
  {#if doc.offer}
    {@render line('note', 'studio-draft-offer', m.documentStudio_draft_found(), offerActions)}
  {/if}
  {#if doc.conflict}
    {@const draft = doc.conflict}
    {#snippet conflictActions()}
      <Button
        variant="outline"
        size="sm"
        class="roomy:min-h-touch"
        onclick={() => {
          void copy(doc.draftText(draft), 'conflict');
        }}
      >
        {copied === 'conflict' ? m.documentStudio_copied() : m.documentStudio_draft_copy()}
      </Button>
      <Button
        variant="outline"
        size="sm"
        class="roomy:min-h-touch"
        data-testid="studio-conflict-discard"
        onclick={() => {
          doc.discardConflict();
        }}
      >
        {m.documentStudio_draft_discard()}
      </Button>
    {/snippet}
    {@render line(
      'warn',
      'studio-draft-conflict',
      m.documentStudio_draft_conflict({ version: draft.base }),
      conflictActions,
    )}
  {/if}
  {#if doc.saving.name === 'stale'}
    {@render line(
      'warn',
      'studio-stale',
      keepsDrafts && !doc.unkept ? m.documentStudio_stale() : m.documentStudio_stale_here_only(),
      staleActions,
    )}
  {:else if doc.saving.name === 'failed'}
    {@render line('warn', 'studio-save-failed', FAILED[doc.saving.reason]())}
  {/if}
  {#if doc.unkept}
    {@render line('warn', 'studio-draft-unkept', m.documentStudio_draft_unkept())}
  {/if}
  {#if doc.status.name === 'ready' && !doc.canWrite}
    {@render line('note', 'studio-read-only', m.documentStudio_read_only())}
  {:else if doc.status.name === 'ready' && !keepsDrafts}
    {@render line('note', 'studio-no-drafts', m.documentStudio_no_drafts())}
  {/if}
</div>

<style>
  /* A basis of its own, not 0: where the buttons do not fit beside it they wrap under it. */
  .text {
    flex: 1 1 16rem;
  }
  .banners {
    flex: none;
    max-height: 40%;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
</style>
