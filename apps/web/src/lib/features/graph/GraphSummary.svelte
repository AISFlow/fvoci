<!--
  The node selected in the knowledge graph: what it is and where, what links
  to it (its backlinks) and what it links to, and a way to open it. A line of
  the lists selects that node in turn.
-->
<script lang="ts">
  import XIcon from '@lucide/svelte/icons/x';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { GraphNode, WorkspaceGraph } from '$lib/state/graph-types.ts';
  import { Button } from '$lib/ui/button/index.js';

  import { KIND_NAMES } from './texts.ts';
  import { linksOf } from './graph.ts';

  interface Props {
    graph: WorkspaceGraph;
    node: GraphNode;
    href: string;
    onOpen: (node: GraphNode) => void;
    onSelect: (node: GraphNode | undefined) => void;
  }

  let { graph, node, href, onOpen, onSelect }: Props = $props();

  const links = $derived(linksOf(graph.nodes, graph.edges, node.id));
  const untitled = () => m['KanbanCard.untitled']();
</script>

{#snippet list(heading: string, nodes: readonly GraphNode[])}
  <section class="min-w-0">
    <h3 class="mb-1 text-xs font-medium text-muted-foreground">{heading}</h3>
    {#if nodes.length === 0}
      <p class="text-sm text-muted-foreground">{m.graph_no_links()}</p>
    {:else}
      <ul class="flex flex-col gap-0.5">
        {#each nodes as other (other.id)}
          <li>
            <button
              type="button"
              class="flex min-h-8 w-full items-center gap-2 rounded-md px-2 text-left text-sm hover:bg-accent roomy:min-h-touch"
              onclick={() => {
                onSelect(other);
              }}
            >
              <span class="min-w-0 flex-1 truncate">{other.title || untitled()}</span>
              <span class="shrink-0 text-xs text-muted-foreground">{KIND_NAMES[other.kind]()}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/snippet}

<aside
  aria-label={m.graph_title()}
  data-testid="graph-summary"
  class="flex max-h-full min-h-0 flex-col gap-3 overflow-y-auto rounded-lg border bg-background p-3 shadow-sm"
>
  <div class="flex items-start gap-2">
    <div class="min-w-0 flex-1">
      <p class="text-xs text-muted-foreground">
        {m.graph_node_place({
          kind: KIND_NAMES[node.kind](),
          container: node.containerTitle || untitled(),
        })}
      </p>
      <h2 class="text-base font-semibold break-words" data-testid="graph-summary-title">
        {node.title || untitled()}
      </h2>
    </div>
    <IconButton
      label={m.graph_close_summary()}
      onclick={() => {
        onSelect(undefined);
      }}
    >
      <XIcon />
    </IconButton>
  </div>
  <Button
    {href}
    data-testid="graph-open"
    class="roomy:h-touch"
    onclick={(event: MouseEvent) => {
      if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
        return;
      }
      event.preventDefault();
      onOpen(node);
    }}
  >
    {m.graph_open()}
  </Button>
  {@render list(m.graph_incoming({ count: links.incoming.length }), links.incoming)}
  {@render list(m.graph_outgoing({ count: links.outgoing.length }), links.outgoing)}
</aside>
