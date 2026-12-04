<!--
  One pair in the list: its name, its status in words, the move of its
  number (`주석 14 → 15`) and the signals it carries, as a button that opens
  its redline and figures below it (one pair open at a time).
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';

  import type { ComparedPair } from './compare/compare.ts';
  import PairDetail from './PairDetail.svelte';
  import { sectionName, shiftText } from './report/model.ts';
  import type { FilingStudio } from './studio.svelte.ts';
  import { riskWords, statusWords } from './words.ts';

  interface Props {
    studio: FilingStudio;
    pair: ComparedPair;
  }

  let { studio, pair }: Props = $props();

  const uid = $props.id();
  const open = $derived(studio.opened === pair.id);
  const name = $derived(sectionName(pair, m.filing_preamble()));
  const shift = $derived(shiftText(pair));
  const risks = $derived(riskWords());
  const status = $derived(statusWords());
</script>

<div class="pair" data-status={pair.status} data-testid="filing-pair">
  <button
    type="button"
    class="head"
    aria-expanded={open}
    aria-controls="{uid}-detail"
    aria-label={m.filing_pair_details({ section: name })}
    onclick={() => (studio.opened = open ? undefined : pair.id)}
  >
    <span class="name">{name}</span>
    <span class="marks">
      <span class="status" data-testid="filing-pair-status">{status[pair.status]}</span>
      {#if shift}
        <span class="shift" data-testid="filing-shift">{shift}</span>
      {/if}
      {#each pair.risks as risk (risk)}
        <span class="risk">{risks[risk]}</span>
      {/each}
    </span>
  </button>
  {#if open}
    <div id="{uid}-detail" class="detail">
      <PairDetail {studio} {pair} />
    </div>
  {/if}
</div>

<style>
  .pair {
    min-width: 0;
    border: 1px solid var(--border);
    border-left-width: 4px;
    border-radius: 0.5rem;
    background-color: var(--background);
  }

  .pair[data-status='added'] {
    border-left-color: var(--diff-added);
  }

  .pair[data-status='removed'] {
    border-left-color: var(--diff-removed);
  }

  .pair[data-status='modified'] {
    border-left-color: var(--option-orange);
  }

  .head {
    display: grid;
    gap: 0.375rem;
    width: 100%;
    min-height: 2.75rem;
    padding: 0.5rem 0.75rem;
    border: 0;
    border-radius: 0.5rem;
    background: none;
    color: var(--foreground);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .head:hover {
    background-color: var(--muted);
  }

  .head:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }

  .name {
    min-width: 0;
    font-size: 0.875rem;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .marks {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
  }

  .status,
  .shift,
  .risk {
    border-radius: 999px;
    padding: 0 0.5rem;
    font-size: 0.75rem;
    line-height: 1.25rem;
    color: var(--foreground);
  }

  .status {
    border: 1px solid var(--border);
  }

  .shift {
    background-color: var(--option-blue);
  }

  .risk {
    background-color: var(--option-red);
  }

  .detail {
    min-width: 0;
    padding: 0.75rem;
    border-top: 1px solid var(--border);
  }
</style>
