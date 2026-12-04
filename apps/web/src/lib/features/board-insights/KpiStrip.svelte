<!--
  The headline counts of the insights: a tile each for the counts the board
  has (insights-texts.ts leaves out what it cannot count), in a row that
  wraps, two to a line on a phone.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';

  import type { KpiTile } from './insights-texts.ts';

  let { tiles }: { tiles: KpiTile[] } = $props();
</script>

<section aria-label={m.insights_kpis()} data-testid="insights-kpis">
  <dl class="tiles">
    {#each tiles as tile (tile.key)}
      <div class="tile" data-kpi={tile.key}>
        <dt class="text-sm text-muted-foreground">{tile.label}</dt>
        <dd class="value">{tile.value}</dd>
        {#if tile.detail}
          <dd class="text-sm text-muted-foreground">{tile.detail}</dd>
        {/if}
      </div>
    {/each}
  </dl>
</section>

<style>
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(8.5rem, 1fr));
    gap: 0.5rem;
  }
  .tile {
    display: grid;
    align-content: start;
    gap: 0.125rem;
    min-width: 0;
    padding: 0.625rem 0.75rem;
    border-radius: 0.625rem;
    background: var(--muted);
    overflow-wrap: anywhere;
  }
  .value {
    font-size: 1.5rem;
    font-weight: 600;
    line-height: 1.2;
  }
</style>
