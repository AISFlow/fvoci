<!--
  The knowledge graph of a workspace (`/w/{workspaceId}/graph`): its boards,
  wikis and courses the reader reads, their cards, pages and units, and what
  links them (graph-types.ts). Chips narrow it to a kind of container, a
  container centers it on one, a search finds a node and selects it. The
  selected node's summary tells what links to it and opens it.

  An answer asked for before the last one is not shown: the filter, the
  center or the workspace changed in between. The layout of an answer is
  worked out once (layout.ts), and the picture is fitted to the screen.
-->
<script lang="ts">
  import ScanIcon from '@lucide/svelte/icons/scan';
  import SearchIcon from '@lucide/svelte/icons/search';
  import ZoomInIcon from '@lucide/svelte/icons/zoom-in';
  import ZoomOutIcon from '@lucide/svelte/icons/zoom-out';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import {
    HOME_VIEWPORT,
    boxOf,
    fitBox,
    zoomAt,
    type Point,
    type Viewport,
    type ZoomRange,
  } from '$lib/logic/viewport.ts';
  import type { GraphNode, WorkspaceGraph } from '$lib/state/graph-types.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';

  import GraphPicture from './GraphPicture.svelte';
  import GraphSummary from './GraphSummary.svelte';
  import { containersOf, GRAPH_FILTERS, kindsOf, searchNode, type GraphFilter } from './graph.ts';
  import { layoutGraph } from './layout.ts';
  import { FILTER_NAMES } from './texts.ts';

  interface Props {
    workspace: Workspace;
    workspaceId: string;
    hrefOf: (node: GraphNode) => string;
    onOpen: (node: GraphNode) => void;
  }

  let { workspace, workspaceId, hrefOf, onOpen }: Props = $props();

  const RANGE: ZoomRange = { min: 0.05, max: 4 };
  const uid = $props.id();

  let filter = $state<GraphFilter>('all');
  let center = $state<string | undefined>();
  let reloads = $state(0);
  let status = $state<'loading' | 'ready' | 'failed'>('loading');
  let graph = $state.raw<WorkspaceGraph | undefined>();
  let positions = $state.raw<ReadonlyMap<string, Point>>(new Map());
  let viewport = $state<Viewport>(HOME_VIEWPORT);
  let selectedId = $state<string | undefined>();
  let search = $state('');
  let missed = $state<string | undefined>();
  let width = $state(0);
  let height = $state(0);
  /** An answer laid out and not yet fitted to the screen. */
  let fitting = $state(false);
  /** The containers a center may be chosen from: those of the last graph not centered. */
  let centers = $state.raw<GraphNode[]>([]);

  const selected = $derived(graph?.nodes.find((node) => node.id === selectedId));

  /** What is asked for: anew whenever the filter or the center changes, or "Try again" is pressed. */
  const asking = $derived({ query: { kinds: kindsOf(filter), containerId: center }, reloads });

  /** Which answer is the last asked for; an earlier one that comes after it is dropped. */
  let asked = 0;
  $effect(() => {
    const graphs = workspace.backend.graph;
    const { query } = asking;
    if (!graphs) return;
    const turn = (asked += 1);
    const stop = new AbortController();
    status = 'loading';
    graphs.read(workspaceId, query, stop.signal).then(
      (answer) => {
        if (turn !== asked) return;
        graph = answer;
        positions = layoutGraph(answer.nodes, answer.edges);
        if (query.containerId === undefined) centers = containersOf(answer.nodes);
        status = 'ready';
        fitting = true;
      },
      () => {
        if (turn === asked && !stop.signal.aborted) status = 'failed';
      },
    );
    return () => {
      stop.abort();
    };
  });

  // A graph just laid out is fitted to the screen once the screen is measured.
  $effect(() => {
    if (!fitting || width === 0 || height === 0) return;
    fitting = false;
    fit();
  });

  function fit(): void {
    const room = { x: 0, y: 0 };
    const box = boxOf(positions.values(), room);
    viewport = fitBox(
      box && { minX: box.minX - 20, minY: box.minY - 20, maxX: box.maxX + 20, maxY: box.maxY + 30 },
      width,
      height,
      24,
      RANGE,
    );
  }

  function zoomBy(factor: number): void {
    viewport = zoomAt(viewport, factor, { x: width / 2, y: height / 2 }, RANGE);
  }

  /** Selects the node and brings it to the middle, as near as the screen allows. */
  function show(node: GraphNode | undefined): void {
    selectedId = node?.id;
    const place = node && positions.get(node.id);
    if (!place) return;
    const zoom = Math.max(viewport.zoom, 1);
    viewport = { x: width / 2 - place.x * zoom, y: height / 2 - place.y * zoom, zoom };
  }

  function find(event: SubmitEvent): void {
    event.preventDefault();
    const found = graph && searchNode(graph.nodes, search);
    missed = found || search.trim() === '' ? undefined : search.trim();
    if (found) show(found);
  }
</script>

<div class="flex h-full min-h-0 flex-col" data-testid="graph-page">
  <header class="flex shrink-0 flex-wrap items-center gap-2 border-b px-3 py-2">
    <h1 class="grow text-base font-semibold">{m.graph_title()}</h1>
    <div role="radiogroup" aria-label={m.graph_filters()} class="chips flex flex-wrap gap-1">
      {#each GRAPH_FILTERS as each (each)}
        <Button
          variant="outline"
          role="radio"
          aria-checked={filter === each}
          data-testid="graph-filter-{each}"
          class="h-8 rounded-full px-3 aria-checked:border-primary roomy:h-touch"
          onclick={() => {
            filter = each;
            center = undefined;
            selectedId = undefined;
          }}
        >
          {FILTER_NAMES[each]()}
        </Button>
      {/each}
    </div>
    <label class="sr-only" for="{uid}-center">{m.graph_center()}</label>
    <select
      id="{uid}-center"
      data-testid="graph-center"
      class="h-8 max-w-48 min-w-0 rounded-lg border border-input-border bg-transparent pr-8 pl-2 text-base text-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none dark:bg-input/30 fine:md:text-sm roomy:min-h-touch"
      value={center ?? ''}
      onchange={(event: Event) => {
        const value = (event.currentTarget as HTMLSelectElement).value;
        center = value === '' ? undefined : value;
        selectedId = undefined;
      }}
    >
      <option value="">{m.graph_center_all()}</option>
      {#each centers as container (container.id)}
        <option value={container.id}>{container.title || m['KanbanCard.untitled']()}</option>
      {/each}
    </select>
    <form class="search relative min-w-0 basis-full" role="search" onsubmit={find}>
      <SearchIcon
        class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
        aria-hidden="true"
      />
      <input
        type="search"
        bind:value={search}
        aria-label={m.graph_search()}
        aria-describedby="{uid}-search-hint"
        placeholder={m.graph_search()}
        data-testid="graph-search"
        class="h-8 w-full rounded-lg border border-input-border bg-transparent pr-2 pl-8 text-base text-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none dark:bg-input/30 fine:md:text-sm roomy:min-h-touch"
      />
      <span id="{uid}-search-hint" class="sr-only">{m.graph_keyboard_hint()}</span>
    </form>
  </header>
  {#if missed}
    <p
      role="status"
      class="shrink-0 px-3 pt-2 text-sm text-muted-foreground"
      data-testid="graph-search-none"
    >
      {m.graph_search_none({ text: missed })}
    </p>
  {/if}
  {#if graph?.truncated && status === 'ready'}
    <p
      role="status"
      data-testid="graph-truncated"
      class="mx-2 mt-2 shrink-0 rounded-md border bg-muted px-3 py-1.5 text-sm"
    >
      {m.graph_truncated({ count: graph.nodes.length })}
    </p>
  {/if}
  <div class="relative min-h-0 flex-1 overflow-hidden">
    {#if status === 'failed'}
      <div class="grid h-full place-items-center p-6 text-center" role="alert">
        <div class="flex flex-col items-center gap-2">
          <p class="text-muted-foreground">{m.graph_failed()}</p>
          <Button
            variant="outline"
            onclick={() => {
              reloads += 1;
            }}
          >
            {m.graph_retry()}
          </Button>
        </div>
      </div>
    {:else if !graph}
      <p class="grid h-full place-items-center text-muted-foreground" role="status">
        {m.app_loading()}
      </p>
    {:else if graph.nodes.length === 0}
      <p
        class="grid h-full place-items-center p-6 text-center text-muted-foreground"
        data-testid="graph-empty"
      >
        {m.graph_empty()}
      </p>
    {:else}
      <GraphPicture
        {graph}
        {positions}
        {viewport}
        range={RANGE}
        selected={selectedId}
        bind:width
        bind:height
        onLook={(next: Viewport) => {
          viewport = next;
        }}
        onSelect={(node: GraphNode | undefined) => {
          selectedId = node?.id;
        }}
        {onOpen}
      />
      <div
        class="pointer-events-none absolute bottom-3 left-2.5 flex gap-3 rounded-md bg-background/95 px-2 py-1 text-xs text-muted-foreground"
        aria-hidden="true"
      >
        <span class="flex items-center gap-1">
          <span class="h-px w-4 bg-muted-foreground"></span>{m.graph_legend_link()}
        </span>
        <span class="flex items-center gap-1">
          <span class="w-4 border-t border-dashed" style:border-color="var(--muted-foreground)"
          ></span>{m.graph_legend_relation()}
        </span>
      </div>
      <div
        class="absolute top-2 left-2.5 flex flex-col gap-1 rounded-lg border bg-background/95 p-1 shadow-sm"
      >
        <IconButton
          label={m.graph_zoom_in()}
          data-testid="graph-zoom-in"
          onclick={() => {
            zoomBy(1.25);
          }}
        >
          <ZoomInIcon />
        </IconButton>
        <IconButton
          label={m.graph_zoom_out()}
          data-testid="graph-zoom-out"
          onclick={() => {
            zoomBy(0.8);
          }}
        >
          <ZoomOutIcon />
        </IconButton>
        <IconButton label={m.graph_fit()} data-testid="graph-fit" onclick={fit}>
          <ScanIcon />
        </IconButton>
      </div>
      {#if selected}
        <div class="summary">
          <GraphSummary {graph} node={selected} href={hrefOf(selected)} {onOpen} onSelect={show} />
        </div>
      {/if}
    {/if}
    {#if status === 'loading' && graph}
      <p
        class="absolute top-2 right-2 rounded-md bg-background/95 px-2 py-1 text-xs text-muted-foreground"
        role="status"
      >
        {m.app_loading()}
      </p>
    {/if}
  </div>
</div>

<style>
  /*
   * What only this page draws is written here and not in utilities: the app's stylesheet loads
   * with every page, this with the graph.
   */
  .chips :global([aria-checked='true']) {
    color: var(--primary);
  }

  .summary {
    position: absolute;
    inset-inline: 0.5rem;
    bottom: 0.5rem;
    max-height: 55%;
  }

  @media (min-width: 40rem) {
    .search {
      flex-basis: 14rem;
    }

    .summary {
      top: 0.5rem;
      left: auto;
      width: 18rem;
      max-height: none;
    }
  }
</style>
