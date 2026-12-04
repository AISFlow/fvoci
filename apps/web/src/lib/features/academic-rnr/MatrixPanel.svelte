<!--
  The studio's coverage tab: how far each source's items are answered
  ("Reviewer 1 5/6"), and how many have nothing written under their
  response heading; then the items in the letter's order, all of them, those
  not answered, or those without a response, each with its code, source,
  severity, stage and where the manuscript changed. Read from the board's
  cards as they are and their bodies as last read ("Read again").
-->
<script lang="ts">
  import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { SEVERITY_LABELS, SOURCE_LABELS, type RnrStage } from '$lib/logic/rnr-schema.ts';
  import { Button } from '$lib/ui/button/index.js';

  import {
    filtered,
    isAnswered,
    lacksResponse,
    progressOf,
    type EntryFilter,
    type RnrEntry,
  } from './coverage.ts';
  import type { RnrStudio } from './studio.svelte.ts';

  interface Props {
    studio: RnrStudio;
    entries: readonly RnrEntry[];
    onReadAgain: () => void;
  }

  let { studio, entries, onReadAgain }: Props = $props();

  const progress = $derived(progressOf(entries));
  const shown = $derived(filtered(entries, studio.filter));

  const FILTERS: { value: EntryFilter; label: () => string }[] = [
    { value: 'all', label: m.rnr_filter_all },
    { value: 'open', label: m.rnr_filter_open },
    { value: 'empty', label: m.rnr_filter_empty },
  ];

  const STAGES: Record<RnrStage, () => string> = {
    todo: m.rnr_stage_todo,
    analysis: m.rnr_stage_analysis,
    revised: m.rnr_stage_revised,
    answered: m.rnr_stage_answered,
  };

  const sourceName = (entry: { source: RnrEntry['source'] }): string =>
    entry.source ? SOURCE_LABELS[entry.source] : m.rnr_other();
</script>

<div class="grid min-w-0 gap-4">
  {#if entries.length === 0}
    <p class="text-sm text-muted-foreground" data-testid="rnr-matrix-empty">
      {m.rnr_matrix_empty()}
    </p>
  {:else}
    <ul
      class="flex flex-wrap gap-2"
      aria-label={m.rnr_matrix_progress()}
      data-testid="rnr-progress"
    >
      {#each progress as one (one.source ?? 'other')}
        {@const name = sourceName(one)}
        <li
          class="rounded-md border px-2 py-1 text-sm"
          aria-label={m.rnr_matrix_progress_of({
            source: name,
            answered: one.answered,
            total: one.total,
          })}
          data-testid="rnr-progress-{one.source ?? 'other'}"
        >
          <span class="font-medium">{name}</span>
          {one.answered}/{one.total}
        </li>
      {/each}
    </ul>
    <div class="flex flex-wrap items-center gap-2">
      <div class="flex flex-wrap gap-1" role="group" aria-label={m.rnr_filter_label()}>
        {#each FILTERS as filter (filter.value)}
          <Button
            variant={studio.filter === filter.value ? 'secondary' : 'ghost'}
            size="sm"
            class="roomy:min-h-touch"
            aria-pressed={studio.filter === filter.value}
            data-testid="rnr-filter-{filter.value}"
            onclick={() => {
              studio.filter = filter.value;
            }}
          >
            {filter.label()}
          </Button>
        {/each}
      </div>
      <Button
        variant="outline"
        size="sm"
        class="ml-auto roomy:min-h-touch"
        disabled={studio.readingBodies}
        data-testid="rnr-read-again"
        onclick={onReadAgain}
      >
        <RefreshCwIcon />
        {studio.readingBodies ? m.rnr_matrix_reading() : m.rnr_matrix_read_again()}
      </Button>
    </div>
    {#if shown.length === 0}
      <p class="text-sm text-muted-foreground">{m.rnr_matrix_none_shown()}</p>
    {:else}
      <ol class="grid min-w-0 gap-2" data-testid="rnr-matrix">
        {#each shown as entry (entry.cardId)}
          <li
            class="grid min-w-0 gap-1 rounded-lg border p-3 text-sm"
            data-testid="rnr-entry"
            data-code={entry.code}
          >
            <div class="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
              <span class="font-mono font-medium">{entry.code || '—'}</span>
              <span class="text-muted-foreground">{sourceName(entry)}</span>
              {#if entry.severity}
                <span class="text-muted-foreground">· {SEVERITY_LABELS[entry.severity]}</span>
              {/if}
              <span
                class={['ml-auto', isAnswered(entry) ? 'font-medium' : 'text-muted-foreground']}
                data-testid="rnr-entry-stage"
              >
                {entry.stage ? STAGES[entry.stage]() : m.rnr_stage_none()}
              </span>
            </div>
            <p class="min-w-0 break-words">{entry.title}</p>
            {#if lacksResponse(entry)}
              <p class="text-destructive" data-testid="rnr-entry-no-response">
                {m.rnr_matrix_no_response()}
              </p>
            {/if}
            {#if entry.location}
              <p class="min-w-0 break-words text-muted-foreground">
                {m.rnr_matrix_location({ location: entry.location })}
              </p>
            {/if}
          </li>
        {/each}
      </ol>
    {/if}
  {/if}
</div>
