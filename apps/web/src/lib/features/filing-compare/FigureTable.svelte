<!--
  The figures of a section in the two years: each item's prior and current
  amount as written (a percentage with its sign, an amount with its unit),
  the change (Δ) in the current year's unit (a percentage's in points) and
  the change in percent, under the unit their tables name (the two units when
  the years name two), or each item beside its own when the section's tables
  name several. Only items whose amounts were read in both years, in units
  that convert, show a change.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';

  import {
    amountText,
    changeText,
    percentText,
    type FigureChange,
    unitsText,
  } from './compare/figures.ts';
  import { sameUnit } from './compare/units.ts';

  interface Props {
    figures: readonly FigureChange[];
    prior: string;
    current: string;
  }

  let { figures, prior, current }: Props = $props();

  /** Whether every item is in the same units: one line tells them, else each item its own. */
  const shared = $derived.by(() => {
    const first = figures[0];
    return !first || figures.every((figure) => unitsText(figure.units) === unitsText(first.units));
  });

  /** The units the reader is told once: the tables', or both years' when they differ. */
  const unitLine = $derived.by(() => {
    const units = figures[0]?.units;
    if (!shared || !units) return undefined;
    const { prior: was, current: is } = units;
    if (was !== undefined && is !== undefined && !sameUnit(was, is)) {
      return m.filing_figures_units({ prior: was, current: is });
    }
    const unit = is ?? was;
    return unit === undefined ? undefined : m.filing_figures_unit({ unit });
  });

  const amount = (figure: FigureChange, side: 'prior' | 'current'): string => {
    const found = figure[side];
    return found ? amountText(found, figure.decimals) : '—';
  };
</script>

<div class="grid min-w-0 gap-1.5">
  <h4 class="text-sm font-semibold">{m.filing_figures()}</h4>
  {#if unitLine}
    <p class="text-sm text-muted-foreground" data-testid="filing-figures-unit">{unitLine}</p>
  {/if}
  <div class="figures" data-testid="filing-figures">
    <table>
      <thead>
        <tr>
          <th scope="col">{m.filing_column_item()}</th>
          <th scope="col">{prior}</th>
          <th scope="col">{current}</th>
          <th scope="col">{m.filing_column_change()}</th>
          <th scope="col">{m.filing_column_percent()}</th>
        </tr>
      </thead>
      <tbody>
        {#each figures as figure, index (index)}
          {@const unit = shared ? undefined : unitsText(figure.units)}
          <tr>
            <th scope="row">
              {figure.label}
              {#if unit}
                <span class="unit">{unit}</span>
              {/if}
            </th>
            <td>{amount(figure, 'prior')}</td>
            <td>{amount(figure, 'current')}</td>
            <td>{changeText(figure, m.filing_points())}</td>
            <td>{percentText(figure)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
</div>

<style>
  .figures {
    min-width: 0;
    max-width: 100%;
    overflow-x: auto;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.8125rem;
    font-variant-numeric: tabular-nums;
  }

  th,
  td {
    border: 1px solid var(--border);
    padding: 0.25rem 0.5rem;
    text-align: right;
    white-space: nowrap;
  }

  thead th,
  tbody th {
    text-align: left;
    font-weight: 600;
  }

  tbody th {
    font-weight: 400;
    white-space: normal;
    min-width: 8rem;
  }

  .unit {
    margin-inline-start: 0.25rem;
    color: var(--muted-foreground);
    font-size: 0.75rem;
  }
</style>
