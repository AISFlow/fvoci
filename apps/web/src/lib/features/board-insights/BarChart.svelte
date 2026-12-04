<!--
  A chart of horizontal bars, drawn whole in SVG (its labels and legend too)
  at the width of its box, so that a saved copy (insights-svg.ts) reads as
  the page does. A row whose parts are several is a stacked bar, its parts
  named by the legend at the top.

  The rows are one stop of the Tab key: the arrow keys, Home and End move
  among them, and Enter or Space (or a press) lists a row's cards. On a
  stacked bar, left and right move among its parts instead (left of the
  first is the whole bar again), and Enter or Space lists the part's cards
  alone, as a press on it does. What the row or part under the pointer or
  the focus counts is said in a line under the chart, which a screen reader
  hears, as it is counted now; every row's name and count are also its own.
-->
<script lang="ts">
  import {
    barLayout,
    barPath,
    legendLayout,
    SWATCH,
    type BarInput,
    type BarRowLayout,
    type LegendItem,
  } from './insights-chart.ts';

  interface Props {
    rows: BarInput[];
    /** Names the chart for a screen reader. */
    label: string;
    /** The parts of a stacked bar, by colour. */
    legend?: LegendItem[] | undefined;
    /** What a row, or one part of it, counts: said as it is pointed at or focused. */
    describe: (rowKey: string, partKey?: string) => string;
    count: (value: number) => string;
    /** The row (`key`) or part (`key/part`) whose cards are listed. */
    selected?: string | undefined;
    onSelect: (rowKey: string, partKey?: string) => void;
    hint: string;
    /** The chart's drawing, for its file. Bindable. */
    svg?: SVGSVGElement | undefined;
    testId: string;
  }

  let {
    rows,
    label,
    legend = [],
    describe,
    count,
    selected,
    onSelect,
    hint,
    svg = $bindable(),
    testId,
  }: Props = $props();

  let width = $state(0);
  let focusAt = $state(0);
  /** The part of the focused row the arrow keys are on; none for the whole row. */
  let partAt = $state<number | undefined>(undefined);
  /** The row (and part of it) last pointed at or focused, by key. */
  let pointed = $state<{ row: string; part?: string | undefined } | undefined>(undefined);

  const legendBox = $derived(legendLayout(legend, Math.max(160, width)));
  const top = $derived(legendBox.height > 0 ? legendBox.height + 8 : 0);
  const layout = $derived(barLayout(rows, width, count));
  /** What the row or part pointed at counts now; the hint where it is no longer drawn. */
  const said = $derived.by(() => {
    const row = pointed && layout.rows.find((one) => one.key === pointed?.row);
    if (!row) return hint;
    const part = row.parts.find((one) => one.key === pointed?.part);
    return describe(row.key, part?.key);
  });
  const height = $derived(top + layout.height);
  const at = $derived(Math.min(focusAt, Math.max(0, layout.rows.length - 1)));
  const barTop = $derived((layout.rowHeight - layout.barHeight) / 2);

  /** Moves the focus to the row `index`, as the arrow keys do. */
  function focusRow(index: number): void {
    const count = layout.rows.length;
    if (count === 0) return;
    focusAt = (index + count) % count;
    partAt = undefined;
    svg?.querySelector<SVGGElement>(`[data-row="${focusAt}"]`)?.focus();
  }

  /** Moves among the parts of a stacked bar, `step` at a time; before the first is the whole bar. */
  function movePart(row: BarRowLayout, step: number): void {
    const next = (partAt ?? -1) + step;
    partAt = next < 0 ? undefined : Math.min(next, row.parts.length - 1);
    pointed = { row: row.key, part: partAt === undefined ? undefined : row.parts[partAt]?.key };
  }

  /** The part of a stacked bar an event happened on; none on a bar of one part. */
  function partOf(event: Event, parts: number): string | undefined {
    if (parts < 2 || !(event.target instanceof Element)) return undefined;
    return event.target.closest('[data-part]')?.getAttribute('data-part') ?? undefined;
  }

  function onkeydown(event: KeyboardEvent, index: number, row: BarRowLayout): void {
    if (row.parts.length > 1 && (event.key === 'ArrowRight' || event.key === 'ArrowLeft')) {
      event.preventDefault();
      movePart(row, event.key === 'ArrowRight' ? 1 : -1);
      return;
    }
    const moves: Record<string, number> = {
      ArrowDown: index + 1,
      ArrowRight: index + 1,
      ArrowUp: index - 1,
      ArrowLeft: index - 1,
      Home: 0,
      End: layout.rows.length - 1,
    };
    const next = moves[event.key];
    if (next !== undefined) {
      event.preventDefault();
      focusRow(next);
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      onSelect(row.key, partAt === undefined ? undefined : row.parts[partAt]?.key);
    }
  }
</script>

<div class="bars" bind:clientWidth={width} data-testid={testId}>
  {#if width > 0}
    <svg
      bind:this={svg}
      viewBox="0 0 {layout.width} {height}"
      width={layout.width}
      {height}
      role="group"
      aria-label={label}
      class="chart"
    >
      {#each legendBox.places as place (place.key)}
        <g data-legend>
          <rect
            x={place.x}
            y={place.y + (20 - SWATCH) / 2}
            width={SWATCH}
            height={SWATCH}
            rx="2"
            class="mark"
            style:fill="var(--{place.color})"
          />
          <text class="legend" x={place.x + SWATCH + 6} y={place.y + 10} dy="0.35em">
            {place.shown}
          </text>
        </g>
      {/each}
      {#each layout.rows as row, index (row.key)}
        {@const y = top + row.y}
        <g
          role="button"
          tabindex={index === at ? 0 : -1}
          aria-label={describe(row.key)}
          aria-pressed={selected === row.key}
          data-row={index}
          data-key={row.key}
          class="row"
          onclick={(event) => {
            onSelect(row.key, partOf(event, row.parts.length));
          }}
          onkeydown={(event) => {
            onkeydown(event, index, row);
          }}
          onfocus={() => {
            if (focusAt !== index) partAt = undefined;
            focusAt = index;
            pointed = {
              row: row.key,
              part: partAt === undefined ? undefined : row.parts[partAt]?.key,
            };
          }}
          onpointermove={(event) => {
            pointed = { row: row.key, part: partOf(event, row.parts.length) };
          }}
        >
          <rect
            class="hit"
            data-export="skip"
            x="0"
            {y}
            width={layout.width}
            height={layout.rowHeight}
          />
          <rect
            class="focus"
            data-export="skip"
            x="1"
            y={y + 1}
            width={layout.width - 2}
            height={layout.rowHeight - 2}
            rx="6"
          />
          <text class="label" x={layout.labelWidth} y={y + layout.rowHeight / 2} dy="0.35em">
            {row.shown}
          </text>
          {#each row.parts as part, partIndex (part.key)}
            <path
              class={[
                'mark',
                selected === `${row.key}/${part.key}` && 'picked',
                index === at && partAt === partIndex && 'aimed',
              ]}
              d={barPath(
                part.x,
                y + barTop,
                part.width,
                layout.barHeight,
                partIndex === row.parts.length - 1,
              )}
              style:fill="var(--{part.color})"
              data-part={part.key}
            />
          {/each}
          <text class="value" x={row.valueX} y={y + layout.rowHeight / 2} dy="0.35em">
            {count(row.total)}
          </text>
          <title>{describe(row.key)}</title>
        </g>
      {/each}
    </svg>
  {/if}
  <p class="readout" aria-live="polite" data-testid="{testId}-readout">{said}</p>
</div>

<style>
  .bars {
    min-width: 0;
  }
  .chart {
    display: block;
    max-width: 100%;
    font-family: inherit;
    font-size: 13px;
  }
  .label {
    fill: var(--foreground);
    text-anchor: end;
  }
  .value,
  .legend {
    fill: var(--muted-foreground);
    font-variant-numeric: tabular-nums;
  }
  .mark {
    stroke: var(--foreground);
    stroke-opacity: 0.25;
    stroke-width: 1;
  }
  .mark.picked {
    stroke-opacity: 1;
    stroke-width: 2;
  }
  .row:focus-visible .mark.aimed {
    stroke: var(--ring);
    stroke-opacity: 1;
    stroke-width: 2;
  }
  .hit {
    fill: transparent;
  }
  .focus {
    fill: none;
    stroke: var(--ring);
    stroke-width: 2;
    opacity: 0;
  }
  .row {
    cursor: pointer;
    outline: none;
  }
  .row:hover .hit {
    fill: var(--muted);
  }
  .row:focus-visible .focus,
  .row[aria-pressed='true'] .focus {
    opacity: 1;
  }
  .readout {
    min-height: 1.25rem;
    margin-top: 0.25rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
  }
</style>
