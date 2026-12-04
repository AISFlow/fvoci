<!--
  Text of a redline as text, never markup: shared text plain, text taken out
  struck through, text written anew underlined (`<del>`, `<ins>`, which a
  screen reader names), and a fold where a long shared run was left out.
  Colour only adds to the marks.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';

  import type { Shown } from './compare/fold.ts';

  interface Props {
    pieces: readonly Shown[];
    testId?: string;
  }

  let { pieces, testId }: Props = $props();

  const count = new Intl.NumberFormat();
</script>

<div class="redline" data-testid={testId}>
  {#each pieces as piece, index (index)}
    {#if piece.step === 'removed'}
      <del>{piece.text}</del>
    {:else if piece.step === 'added'}
      <ins>{piece.text}</ins>
    {:else if piece.step === 'folded'}
      <span class="folded">{m.filing_folded({ count: count.format(piece.count) })}</span>
    {:else}
      <span>{piece.text}</span>
    {/if}
  {:else}
    <span class="folded">{m.filing_no_text()}</span>
  {/each}
</div>

<style>
  .redline {
    min-width: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: 0.875rem;
    line-height: 1.6;
    tab-size: 4;
  }

  del {
    background-color: var(--diff-removed-line);
    color: var(--diff-removed);
    text-decoration-line: line-through;
  }

  ins {
    background-color: var(--diff-added-line);
    color: var(--diff-added);
    text-decoration-line: underline;
  }

  .folded {
    display: block;
    margin: 0.25rem 0;
    color: var(--muted-foreground);
    font-style: italic;
    white-space: normal;
  }
</style>
