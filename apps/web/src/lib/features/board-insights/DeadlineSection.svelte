<!--
  When the open cards are due, by a date property (the board's due date at
  first): overdue, today, the rest of this week, the next 30 days, later,
  and with no date, each card in one of them. Done cards are no deadlines:
  they are left out, and a line says how many. Shown where the board has a
  date property.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';

  import BarChart from './BarChart.svelte';
  import ChartSection from './ChartSection.svelte';
  import type { InsightsState, SectionId } from './insights-state.svelte.ts';
  import { horizonLabel, type Formats } from './insights-texts.ts';
  import PropertySelect from './PropertySelect.svelte';

  interface Props {
    insights: InsightsState;
    format: Formats;
    drillOf: Snippet<[SectionId]>;
    onDownload: (svg: SVGSVGElement, title: string) => void;
  }

  let { insights, format, drillOf, onDownload }: Props = $props();

  let svg = $state<SVGSVGElement | undefined>(undefined);

  const horizon = $derived(insights.horizon);
  const title = $derived(
    horizon
      ? m.insights_chart_label({ title: m.insights_deadlines(), property: horizon.property.name })
      : m.insights_deadlines(),
  );
  const selected = $derived(
    insights.selection?.section === 'deadlines' ? insights.selection.key : undefined,
  );
  /** The cards the horizon counts: the open ones. */
  const counted = $derived(
    horizon ? horizon.buckets.reduce((sum, bucket) => sum + bucket.cardIds.length, 0) : 0,
  );

  function describe(key: string): string {
    const bucket = horizon?.buckets.find((one) => one.key === key);
    if (!bucket) return key;
    const count = bucket.cardIds.length;
    return m.insights_mark({
      label: horizonLabel(bucket.key),
      count: format.count(count),
      share: format.percent(counted === 0 ? 0 : count / counted),
    });
  }
</script>

{#snippet controls()}
  {#if horizon}
    <PropertySelect
      label={m.insights_deadline_property()}
      properties={insights.dates}
      value={horizon.property.id}
      testId="insights-date-property"
      onchange={(id: string) => {
        insights.dateId = id;
        insights.selection = undefined;
      }}
    />
  {/if}
{/snippet}

{#if horizon}
  <ChartSection
    {title}
    testId="insights-deadlines"
    controls={insights.dates.length > 1 ? controls : undefined}
    onDownload={() => {
      if (svg) onDownload(svg, title);
    }}
  >
    <BarChart
      bind:svg
      rows={insights.horizonBars}
      label={title}
      describe={(key: string) => describe(key)}
      count={format.count}
      {selected}
      hint={m.insights_readout_hint()}
      testId="insights-deadline-bars"
      onSelect={(key: string) => {
        insights.choose('deadlines', key);
      }}
    />
    {#if horizon.doneLeftOut > 0}
      <p class="text-sm text-muted-foreground" data-testid="insights-done-left-out">
        {m.insights_deadlines_done({ count: format.count(horizon.doneLeftOut) })}
      </p>
    {/if}
    {#snippet drill()}
      {@render drillOf('deadlines')}
    {/snippet}
  </ChartSection>
{/if}
