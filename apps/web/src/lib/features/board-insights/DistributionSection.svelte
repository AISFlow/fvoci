<!--
  How the cards are spread over the values of one property: the property
  chosen (the view's grouping at first), drawn as bars or as a donut. A
  donut is offered only where the parts make a whole: where a card can hold
  several values (a multi-select, several people) the bars stay, each a
  share of the cards, and a line says why.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  import BarChart from './BarChart.svelte';
  import ChartSection from './ChartSection.svelte';
  import DonutChart from './DonutChart.svelte';
  import type { ChartKind, InsightsState, SectionId } from './insights-state.svelte.ts';
  import type { Formats } from './insights-texts.ts';
  import PropertySelect from './PropertySelect.svelte';

  interface Props {
    insights: InsightsState;
    format: Formats;
    drillOf: Snippet<[SectionId]>;
    onDownload: (svg: SVGSVGElement, title: string) => void;
  }

  let { insights, format, drillOf, onDownload }: Props = $props();

  const uid = $props.id();
  let svg = $state<SVGSVGElement | undefined>(undefined);

  const distribution = $derived(insights.distribution);
  const title = $derived(
    distribution
      ? m.insights_chart_label({
          title: m.insights_distribution(),
          property: distribution.property.name,
        })
      : m.insights_distribution(),
  );
  /** The part listed, by the key of the chart it was pressed on (a bar's, or the donut's). */
  const selected = $derived.by(() => {
    const selection = insights.selection;
    if (selection?.section !== 'distribution') return { bar: undefined, donut: undefined };
    return selection.donut
      ? { bar: undefined, donut: selection.key }
      : { bar: selection.key, donut: undefined };
  });

  const shareOf = (count: number): string => {
    const total = distribution?.total ?? 0;
    return format.percent(total === 0 ? 0 : count / total);
  };

  /** What a part of the cards counts, as it is said. */
  const said = (label: string, count: number): string =>
    m.insights_mark({ label, count: format.count(count), share: shareOf(count) });

  /** A bar's part, by its bucket's key. */
  function describeBar(key: string): string {
    const bucket = distribution?.buckets.find((one) => one.key === key);
    return bucket ? said(bucket.label, bucket.cardIds.length) : key;
  }

  /** A donut's part, by its own key: one part kept whole, or those folded into "Other". */
  const donutPart = (key: string) => insights.donutParts.find((part) => part.key === key);

  function describeDonut(key: string): string {
    const part = donutPart(key);
    return part ? said(part.label, part.count) : key;
  }

  function choose(kind: ChartKind): void {
    insights.chart = kind;
    insights.selection = undefined;
  }
</script>

{#if distribution}
  <ChartSection
    {title}
    testId="insights-distribution"
    onDownload={() => {
      if (svg) onDownload(svg, title);
    }}
  >
    {#snippet controls()}
      <PropertySelect
        label={m.insights_group_by()}
        properties={insights.groupable}
        value={distribution.property.id}
        testId="insights-group-by"
        onchange={(id: string) => {
          insights.groupId = id;
          insights.selection = undefined;
        }}
      />
      <div role="group" aria-label={m.insights_chart_kind()} class="flex gap-1">
        {#each [['bar', m.insights_bar()], ['donut', m.insights_donut()]] as const as [kind, word] (kind)}
          <Button
            variant="outline"
            aria-pressed={(kind === 'donut') === insights.donut}
            aria-describedby={kind === 'donut' && distribution.multi ? `${uid}-multi` : undefined}
            disabled={kind === 'donut' && distribution.multi}
            data-testid="insights-chart-{kind}"
            class="shrink-0 gap-1.5 px-2.5 aria-pressed:border-primary aria-pressed:bg-primary/10 aria-pressed:text-primary roomy:h-touch roomy:px-3"
            onclick={() => {
              choose(kind);
            }}
          >
            {word}
          </Button>
        {/each}
      </div>
    {/snippet}
    {#if distribution.multi}
      <p id="{uid}-multi" class="text-sm text-muted-foreground">{m.insights_donut_multi()}</p>
    {/if}
    {#if insights.donut}
      <DonutChart
        bind:svg
        parts={insights.donutParts}
        label={title}
        total={distribution.total}
        describe={describeDonut}
        count={format.count}
        share={(key: string) => shareOf(donutPart(key)?.count ?? 0)}
        selected={selected.donut}
        hint={m.insights_readout_hint_donut()}
        testId="insights-donut"
        onSelect={(key: string) => {
          insights.choose('distribution', key);
        }}
      />
    {:else}
      <BarChart
        bind:svg
        rows={insights.distributionBars}
        label={title}
        describe={(key: string) => describeBar(key)}
        count={format.count}
        selected={selected.bar}
        hint={m.insights_readout_hint()}
        testId="insights-bars"
        onSelect={(key: string) => {
          insights.choose('distribution', key);
        }}
      />
    {/if}
    {#snippet drill()}
      {@render drillOf('distribution')}
    {/snippet}
  </ChartSection>
{:else}
  <p class="text-sm text-muted-foreground" data-testid="insights-no-groupable">
    {m.insights_no_groupable()}
  </p>
{/if}
