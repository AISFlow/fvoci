<!--
  An open pair: its heading when its words changed (the prior year's struck
  through, the current year's written anew), its redline, side by side (the
  prior year's text with what was taken out, the current year's with what
  was written) or as one text, by words or by sentences, a notice where part
  of it was too large to compare finely, and the figures that the two years
  give. Reckoned only for the pair that is open, and anew only when it or the
  look changes.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  import type { ComparedPair } from './compare/compare.ts';
  import { figureChanges } from './compare/figures.ts';
  import { foldPieces, sideOf } from './compare/fold.ts';
  import { redline, type RedlineLevel } from './compare/redline.ts';
  import FigureTable from './FigureTable.svelte';
  import RedlineText from './RedlineText.svelte';
  import type { FilingStudio, RedlineView } from './studio.svelte.ts';

  interface Props {
    studio: FilingStudio;
    pair: ComparedPair;
  }

  let { studio, pair }: Props = $props();

  const uid = $props.id();

  const VIEWS: { value: RedlineView; label: () => string }[] = [
    { value: 'split', label: m.filing_view_split },
    { value: 'unified', label: m.filing_view_unified },
  ];
  const LEVELS: { value: RedlineLevel; label: () => string }[] = [
    { value: 'word', label: m.filing_level_word },
    { value: 'sentence', label: m.filing_level_sentence },
  ];

  const lined = $derived(redline(pair.prior?.body ?? '', pair.current?.body ?? '', studio.level));
  const figures = $derived(
    pair.prior && pair.current
      ? figureChanges(pair.prior.body, pair.current.body).filter((figure) => figure.change !== 0)
      : [],
  );
  const periods = $derived({
    prior: studio.comparison?.prior.period ?? '',
    current: studio.comparison?.current.period ?? '',
  });
</script>

{#snippet choice<T extends string>(
  label: string,
  options: { value: T; label: () => string }[],
  value: T,
  choose: (value: T) => void,
)}
  <div class="flex flex-wrap items-center gap-2" role="group" aria-label={label}>
    {#each options as option (option.value)}
      <Button
        size="sm"
        variant={value === option.value ? 'secondary' : 'ghost'}
        class="roomy:min-h-touch"
        aria-pressed={value === option.value}
        onclick={() => {
          choose(option.value);
        }}
      >
        {option.label()}
      </Button>
    {/each}
  </div>
{/snippet}

<div class="grid min-w-0 gap-3" data-testid="filing-detail">
  {#if pair.renamed}
    <p class="renamed" data-testid="filing-renamed">
      <span class="font-semibold">{m.filing_heading_changed()}:</span>
      <del>{pair.renamed.from}</del>
      <span aria-hidden="true">→</span>
      <ins>{pair.renamed.to}</ins>
    </p>
  {/if}
  <div class="flex flex-wrap gap-x-4 gap-y-2">
    {@render choice(m.filing_view(), VIEWS, studio.view, (view) => (studio.view = view))}
    {@render choice(m.filing_level(), LEVELS, studio.level, (level) => (studio.level = level))}
  </div>
  {#if lined.fellBack}
    <p role="note" class="text-sm text-muted-foreground" data-testid="filing-fell-back">
      {m.filing_fell_back()}
    </p>
  {/if}
  {#if studio.view === 'split'}
    <div class="split">
      <section class="grid min-w-0 gap-1" aria-labelledby="{uid}-prior">
        <h4 id="{uid}-prior" class="text-xs font-semibold text-muted-foreground">
          {periods.prior}
        </h4>
        <RedlineText
          pieces={foldPieces(sideOf(lined.pieces, 'prior'))}
          testId="filing-redline-prior"
        />
      </section>
      <section class="grid min-w-0 gap-1" aria-labelledby="{uid}-current">
        <h4 id="{uid}-current" class="text-xs font-semibold text-muted-foreground">
          {periods.current}
        </h4>
        <RedlineText
          pieces={foldPieces(sideOf(lined.pieces, 'current'))}
          testId="filing-redline-current"
        />
      </section>
    </div>
  {:else}
    <RedlineText pieces={foldPieces(lined.pieces)} testId="filing-redline-unified" />
  {/if}
  {#if figures.length > 0}
    <FigureTable {figures} prior={periods.prior} current={periods.current} />
  {/if}
</div>

<style>
  .renamed {
    min-width: 0;
    overflow-wrap: anywhere;
    font-size: 0.875rem;
    line-height: 1.6;
  }

  .renamed del {
    background-color: var(--diff-removed-line);
    color: var(--diff-removed);
    text-decoration-line: line-through;
  }

  .renamed ins {
    background-color: var(--diff-added-line);
    color: var(--diff-added);
    text-decoration-line: underline;
  }

  .split {
    display: grid;
    gap: 0.75rem;
    min-width: 0;
  }

  @media (min-width: 40rem) {
    .split {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }
  }
</style>
