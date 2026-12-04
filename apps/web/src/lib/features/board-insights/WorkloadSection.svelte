<!--
  Who has how many cards: a stacked bar per person of the person property
  chosen (and one for the cards that name nobody), split by a status (a
  select property; the board's status at first, or none), so that the one
  whose cards pile up in "Blocked" stands out. Shown where the board has a
  person property.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';

  import BarChart from './BarChart.svelte';
  import ChartSection from './ChartSection.svelte';
  import type { InsightsState, SectionId } from './insights-state.svelte.ts';
  import type { Formats } from './insights-texts.ts';
  import PropertySelect from './PropertySelect.svelte';

  interface Props {
    insights: InsightsState;
    format: Formats;
    drillOf: Snippet<[SectionId]>;
    onDownload: (svg: SVGSVGElement, title: string) => void;
  }

  let { insights, format, drillOf, onDownload }: Props = $props();

  let svg = $state<SVGSVGElement | undefined>(undefined);

  const workload = $derived(insights.workload);
  const title = $derived(
    workload
      ? m.insights_chart_label({ title: m.insights_workload(), property: workload.person.name })
      : m.insights_workload(),
  );
  const selected = $derived.by(() => {
    const selection = insights.selection;
    if (selection?.section !== 'workload') return undefined;
    return selection.part === undefined ? selection.key : `${selection.key}/${selection.part}`;
  });

  function describe(rowKey: string, partKey?: string): string {
    const row = workload?.rows.find((one) => one.key === rowKey);
    if (!row) return rowKey;
    const total = insights.cards.length;
    const share = (count: number) => format.percent(total === 0 ? 0 : count / total);
    const part = row.segments.find((segment) => segment.key === partKey);
    if (part) {
      const count = part.cardIds.length;
      const label = `${row.label} · ${part.label}`;
      return m.insights_mark({ label, count: format.count(count), share: share(count) });
    }
    const count = row.cardIds.length;
    const parts =
      row.segments.length > 1
        ? ` — ${row.segments.map((s) => `${s.label} ${format.count(s.cardIds.length)}`).join(', ')}`
        : '';
    const mark = m.insights_mark({
      label: row.label,
      count: format.count(count),
      share: share(count),
    });
    return `${mark}${parts}`;
  }
</script>

{#snippet controls()}
  {#if workload && insights.people.length > 1}
    <PropertySelect
      label={m.insights_workload_person()}
      properties={insights.people}
      value={workload.person.id}
      testId="insights-person"
      onchange={(id: string) => {
        insights.personId = id;
        insights.selection = undefined;
      }}
    />
  {/if}
  {#if workload && insights.statuses.length > 0}
    <PropertySelect
      label={m.insights_workload_status()}
      properties={insights.statuses}
      value={workload.status?.id ?? ''}
      none={m.insights_workload_none()}
      testId="insights-status-property"
      onchange={(id: string) => {
        insights.statusId = id;
        insights.selection = undefined;
      }}
    />
  {/if}
{/snippet}

{#if workload}
  <ChartSection
    {title}
    testId="insights-workload"
    controls={insights.people.length > 1 || insights.statuses.length > 0 ? controls : undefined}
    onDownload={() => {
      if (svg) onDownload(svg, title);
    }}
  >
    <BarChart
      bind:svg
      rows={insights.workloadBars}
      legend={insights.workloadLegend}
      label={title}
      {describe}
      count={format.count}
      {selected}
      hint={workload.status ? m.insights_readout_hint_parts() : m.insights_readout_hint()}
      testId="insights-workload-bars"
      onSelect={(key: string, part?: string) => {
        insights.choose('workload', key, part);
      }}
    />
    {#snippet drill()}
      {@render drillOf('workload')}
    {/snippet}
  </ChartSection>
{/if}
