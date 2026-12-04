<!--
  A donut of the parts of a whole, drawn whole in SVG with its legend: the
  donut beside the legend where there is room, above it where there is not.
  Slices are parted by a gap of the surface; the total is in the hole.

  The legend's rows, a finger's height each, are the chart's stop of the Tab
  key and what is pressed (a slice can be pressed too): the arrow keys, Home
  and End move among them, Enter or Space lists a part's cards. What the
  part pointed at or focused counts is said in the line under the chart, as
  it is counted now.
-->
<script lang="ts">
  import { donutLayout, donutSlices, SWATCH } from './insights-chart.ts';

  interface Part {
    key: string;
    label: string;
    count: number;
    color: string;
  }

  interface Props {
    parts: Part[];
    label: string;
    total: number;
    describe: (key: string) => string;
    count: (value: number) => string;
    share: (key: string) => string;
    selected?: string | undefined;
    onSelect: (key: string) => void;
    hint: string;
    svg?: SVGSVGElement | undefined;
    testId: string;
  }

  let {
    parts,
    label,
    total,
    describe,
    count,
    share,
    selected,
    onSelect,
    hint,
    svg = $bindable(),
    testId,
  }: Props = $props();

  let width = $state(0);
  let focusAt = $state(0);
  /** The part last pointed at or focused, by key. */
  let pointed = $state<string | undefined>(undefined);

  const layout = $derived(donutLayout(parts, width));
  const slices = $derived(donutSlices(parts, layout.cx, layout.cy, layout.outer, layout.inner));
  const at = $derived(Math.min(focusAt, Math.max(0, parts.length - 1)));
  /** What the part pointed at counts now; the hint where it is no longer drawn. */
  const said = $derived(
    pointed !== undefined && parts.some((part) => part.key === pointed) ? describe(pointed) : hint,
  );

  function focusRow(index: number): void {
    const many = layout.rows.length;
    if (many === 0) return;
    focusAt = (index + many) % many;
    svg?.querySelector<SVGGElement>(`[data-row="${focusAt}"]`)?.focus();
  }

  function onkeydown(event: KeyboardEvent, index: number, key: string): void {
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
      onSelect(key);
    }
  }
</script>

<div class="donut" bind:clientWidth={width} data-testid={testId}>
  {#if width > 0}
    <svg
      bind:this={svg}
      viewBox="0 0 {layout.width} {layout.height}"
      width={layout.width}
      height={layout.height}
      role="group"
      aria-label={label}
      class="chart"
    >
      {#each slices as slice (slice.key)}
        <path
          class={['slice', selected === slice.key && 'picked']}
          d={slice.path}
          fill-rule="evenodd"
          style:fill="var(--{slice.color})"
          data-slice={slice.key}
          aria-hidden="true"
          onclick={() => {
            onSelect(slice.key);
          }}
          onpointerenter={() => (pointed = slice.key)}
        >
          <title>{describe(slice.key)}</title>
        </path>
      {/each}
      <text class="total" x={layout.cx} y={layout.cy} dy="0.35em">{count(total)}</text>
      {#each layout.rows as row, index (row.key)}
        <g
          role="button"
          tabindex={index === at ? 0 : -1}
          aria-label={describe(row.key)}
          aria-pressed={selected === row.key}
          data-row={index}
          data-key={row.key}
          class="row"
          onclick={() => {
            onSelect(row.key);
          }}
          onkeydown={(event) => {
            onkeydown(event, index, row.key);
          }}
          onfocus={() => {
            focusAt = index;
            pointed = row.key;
          }}
          onpointerenter={() => (pointed = row.key)}
        >
          <rect
            class="hit"
            data-export="skip"
            x={row.x}
            y={row.y}
            width={layout.width - row.x}
            height="44"
            rx="6"
          />
          <rect
            x={row.x + 4}
            y={row.y + 22 - SWATCH / 2}
            width={SWATCH}
            height={SWATCH}
            rx="2"
            class="swatch"
            style:fill="var(--{row.color})"
          />
          <text class="label" x={row.x + SWATCH + 12} y={row.y + 22} dy="0.35em">{row.shown}</text>
          <text class="value" x={row.valueX} y={row.y + 22} dy="0.35em">
            {count(parts[index]?.count ?? 0)} · {share(row.key)}
          </text>
          <title>{describe(row.key)}</title>
        </g>
      {/each}
    </svg>
  {/if}
  <p class="readout" aria-live="polite" data-testid="{testId}-readout">{said}</p>
</div>

<style>
  .donut {
    min-width: 0;
  }
  .chart {
    display: block;
    max-width: 100%;
    font-family: inherit;
    font-size: 13px;
  }
  .slice {
    stroke: var(--popover);
    stroke-width: 2;
    cursor: pointer;
  }
  .slice.picked {
    stroke: var(--foreground);
  }
  .swatch {
    stroke: var(--foreground);
    stroke-opacity: 0.25;
    stroke-width: 1;
  }
  .total {
    fill: var(--foreground);
    font-size: 20px;
    font-weight: 600;
    text-anchor: middle;
  }
  .label {
    fill: var(--foreground);
  }
  .value {
    fill: var(--muted-foreground);
    font-variant-numeric: tabular-nums;
    text-anchor: end;
  }
  .hit {
    fill: transparent;
    stroke: var(--ring);
    stroke-width: 2;
    stroke-opacity: 0;
  }
  .row {
    cursor: pointer;
    outline: none;
  }
  .row:hover .hit {
    fill: var(--muted);
  }
  .row:focus-visible .hit,
  .row[aria-pressed='true'] .hit {
    stroke-opacity: 1;
  }
  .readout {
    min-height: 1.25rem;
    margin-top: 0.25rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
  }
</style>
