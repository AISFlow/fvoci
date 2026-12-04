<!--
  The numbers of one number property: a line for all the cards counted, and
  one for each part of the distribution, with count, missing, sum, mean,
  median, the quartiles and the extremes (insights-stats.ts). The table
  scrolls sideways on its own where it is wider than its box, so that the
  page never does.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';

  import { statCells, statHeaders, type NumbersReport } from './insights-report.ts';
  import type { Formats } from './insights-texts.ts';

  let { numbers, format }: { numbers: NumbersReport; format: Formats } = $props();

  const headers = $derived(statHeaders());
  /** The line of all the cards, then a line per part; keyed apart, whatever a part's key is. */
  const lines = $derived([
    {
      key: 'summary',
      label: m.insights_all_cards(),
      color: '',
      cells: statCells(numbers.overall, format),
    },
    ...numbers.lines.map((line) => ({
      key: `part:${line.key}`,
      label: line.label,
      color: line.color,
      cells: statCells(line.stats, format),
    })),
  ]);
</script>

<div class="scroll" data-testid="insights-numbers-table">
  <table class="text-sm">
    <thead>
      <tr>
        {#each headers as header, at (at)}
          <th scope="col" class={[at > 0 && 'num']}>{header}</th>
        {/each}
      </tr>
    </thead>
    <tbody>
      {#each lines as line (line.key)}
        <tr data-line={line.key}>
          <th scope="row">
            {#if line.color}
              <span class="swatch" style:background="var(--{line.color})"></span>
            {/if}
            {line.label}
          </th>
          {#each line.cells as value, at (at)}
            <td class="num">{value}</td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  .scroll {
    min-width: 0;
    max-width: 100%;
    overflow-x: auto;
    overscroll-behavior-x: contain;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 0.375rem 0.5rem;
    border-bottom: 1px solid var(--border);
    text-align: start;
    white-space: nowrap;
  }
  thead th {
    color: var(--muted-foreground);
    font-weight: 500;
  }
  tbody th {
    font-weight: 500;
    max-width: 12rem;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .num {
    text-align: end;
    font-variant-numeric: tabular-nums;
  }
  .swatch {
    display: inline-block;
    width: 0.625rem;
    height: 0.625rem;
    margin-inline-end: 0.375rem;
    border-radius: 2px;
    box-shadow: inset 0 0 0 1px var(--border);
  }
</style>
