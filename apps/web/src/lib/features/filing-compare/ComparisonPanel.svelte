<!--
  The studio's second tab: what was compared (the years, how many sections,
  how each filing was cut when it had no headings of a filing), the signals
  of risk, which pairs to show (the changes first, or one status, or all)
  and a search through them, the pairs themselves, each opening to its
  redline and figures, and what to do with the comparison: put its summary
  into the body or save its report.
-->
<script lang="ts">
  import type { Editor } from '@tiptap/core';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import type { PairStatus } from './compare/align.ts';
  import type { PairFilter } from './compare/compare.ts';
  import { MAX_SECTIONS } from './parse/limits.ts';
  import PairItem from './PairItem.svelte';
  import ReportActions from './ReportActions.svelte';
  import RiskRadar from './RiskRadar.svelte';
  import type { FilingStudio } from './studio.svelte.ts';
  import { statusWords } from './words.ts';

  interface Props {
    studio: FilingStudio;
    /** The editor of the body now: made anew when its room is joined again. */
    editor: Editor | undefined;
    /** Says what came of an action, in the studio's status line. */
    onSaid: (text: string) => void;
  }

  let { studio, editor, onSaid }: Props = $props();

  const uid = $props.id();
  const comparison = $derived(studio.comparison);
  const status = $derived(statusWords());

  const FILTERS: PairFilter[] = ['changes', 'added', 'removed', 'modified', 'unchanged', 'all'];

  /** A filter's name with how many pairs it shows. */
  function filterName(filter: PairFilter, counts: Record<PairStatus, number>): string {
    const changes = counts.added + counts.removed + counts.modified;
    if (filter === 'changes') return `${m.filing_filter_changes()} (${changes})`;
    if (filter === 'all') return `${m.filing_filter_all()} (${changes + counts.unchanged})`;
    return `${status[filter]} (${counts[filter]})`;
  }

  /** What is said of how a filing was cut, when not at a filing's headings. */
  const cutNotes = $derived(
    comparison
      ? [comparison.prior, comparison.current].flatMap((filing) => {
          const { period } = filing;
          const notes: string[] = [];
          if (filing.segmented.by === 'headings') notes.push(m.filing_cut_headings({ period }));
          if (filing.segmented.by === 'paragraphs') notes.push(m.filing_cut_paragraphs({ period }));
          if (filing.segmented.capped)
            notes.push(m.filing_cut_capped({ period, count: MAX_SECTIONS }));
          return notes;
        })
      : [],
  );
</script>

<div class="grid min-w-0 gap-4">
  {#if !comparison}
    <p class="text-sm text-muted-foreground">{m.filing_needs_comparison()}</p>
  {:else}
    <p class="text-sm font-semibold" data-testid="filing-summary">
      {m.filing_summary({
        prior: comparison.prior.period,
        current: comparison.current.period,
        sections: comparison.pairs.length,
      })}
    </p>
    {#if studio.stale}
      <p role="alert" class="text-sm text-destructive" data-testid="filing-stale">
        {m.filing_stale()}
      </p>
    {/if}
    {#each cutNotes as note, index (index)}
      <p class="text-sm text-muted-foreground">{note}</p>
    {/each}

    <RiskRadar radar={comparison.radar} />

    <div class="grid gap-1.5">
      <span id="{uid}-filter" class="text-sm font-medium">{m.filing_filter()}</span>
      <div
        class="flex flex-wrap gap-2"
        role="group"
        aria-labelledby="{uid}-filter"
        data-testid="filing-filter"
      >
        {#each FILTERS as filter (filter)}
          <Button
            variant={studio.filter === filter ? 'default' : 'outline'}
            class="roomy:min-h-touch"
            aria-pressed={studio.filter === filter}
            onclick={() => (studio.filter = filter)}
          >
            {filterName(filter, comparison.counts)}
          </Button>
        {/each}
      </div>
    </div>
    <div class="grid gap-1.5">
      <Label for="{uid}-search">{m.filing_search()}</Label>
      <Input
        id="{uid}-search"
        type="search"
        bind:value={studio.query}
        placeholder={m.filing_search_placeholder()}
        class="roomy:min-h-touch"
        data-testid="filing-search"
      />
    </div>

    {#if studio.shown.length === 0}
      <p class="text-sm text-muted-foreground">{m.filing_none_shown()}</p>
    {:else}
      <ul class="pairs" data-testid="filing-pairs">
        {#each studio.shown as pair (pair.id)}
          <li>
            <PairItem {studio} {pair} />
          </li>
        {/each}
      </ul>
    {/if}

    <ReportActions {comparison} {editor} {onSaid} />
  {/if}
</div>

<style>
  .pairs {
    display: grid;
    gap: 0.5rem;
    min-width: 0;
    margin: 0;
    padding: 0;
    list-style: none;
  }
</style>
