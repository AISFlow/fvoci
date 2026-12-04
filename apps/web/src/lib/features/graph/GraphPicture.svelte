<!--
  The knowledge graph drawn: an edge as a line (dashed for a card relation),
  a node as a dot as large as it is linked, colored by its kind, named where
  there is room or it is in question. Pointing at a node lights it and its
  neighbors and dims the rest; a press selects it, a double press opens it.
  The plane moves under the pointer or a finger, zooms with the wheel or two
  fingers.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import {
    panBy,
    Pressed,
    spanOf,
    wheelFactor,
    zoomAt,
    type Point,
    type Viewport,
    type ZoomRange,
  } from '$lib/logic/viewport.ts';
  import type { GraphNode, WorkspaceGraph } from '$lib/state/graph-types.ts';

  import { neighborhood, nodeRadius } from './layout.ts';

  interface Props {
    graph: WorkspaceGraph;
    positions: ReadonlyMap<string, Point>;
    viewport: Viewport;
    range: ZoomRange;
    selected: string | undefined;
    width: number;
    height: number;
    onLook: (viewport: Viewport) => void;
    onSelect: (node: GraphNode | undefined) => void;
    onOpen: (node: GraphNode) => void;
  }

  let {
    graph,
    positions,
    viewport,
    range,
    selected,
    width = $bindable(0),
    height = $bindable(0),
    onLook,
    onSelect,
    onOpen,
  }: Props = $props();

  let hovered = $state<string | undefined>();
  const focus = $derived(hovered ?? selected);
  const near = $derived(focus === undefined ? undefined : neighborhood(graph.edges, focus));
  const byId = $derived(new Map(graph.nodes.map((node) => [node.id, node])));

  const pointers = new Pressed();
  let last: Point | undefined;
  let spread = 0;
  let moved = 0;

  /**
   * A hue for each kind of container, the theme's own; a container is drawn larger than what
   * is in it. Painted by the style of each shape, so that the app's stylesheet, which every
   * page loads, has nothing of the graph.
   */
  const FILLS: Record<GraphNode['kind'], string> = {
    board: 'var(--option-blue)',
    card: 'var(--option-blue)',
    wiki: 'var(--option-green)',
    page: 'var(--option-green)',
    course: 'var(--option-orange)',
    unit: 'var(--option-orange)',
  };

  function at(event: PointerEvent | WheelEvent, surface: Element): Point {
    const rect = surface.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  function nodeOf(target: EventTarget | null): GraphNode | undefined {
    const id =
      target instanceof Element
        ? target.closest<SVGElement>('[data-node-id]')?.dataset.nodeId
        : undefined;
    return id === undefined ? undefined : byId.get(id);
  }

  /** The node under the pointer: of the target, unless the picture took the pointer before. */
  function nodeUnder(event: MouseEvent): GraphNode | undefined {
    const target = event.target;
    if (target instanceof Element && target !== event.currentTarget) return nodeOf(target);
    return nodeOf(document.elementFromPoint(event.clientX, event.clientY));
  }

  /**
   * The picture takes the pointer once it pans or pinches, not on the press: a press that
   * does not move picks the node under it.
   */
  function capture(event: PointerEvent): void {
    const surface = event.currentTarget as SVGSVGElement;
    if (!surface.hasPointerCapture(event.pointerId)) surface.setPointerCapture(event.pointerId);
  }

  function onpointerdown(event: PointerEvent): void {
    const surface = event.currentTarget as SVGSVGElement;
    pointers.set(event.pointerId, at(event, surface));
    const pair = pointers.pair();
    last = pointers.first();
    spread = pair ? spanOf(pair).distance : 0;
    moved = 0;
  }

  function onpointermove(event: PointerEvent): void {
    const surface = event.currentTarget as SVGSVGElement;
    if (!pointers.has(event.pointerId)) {
      if (event.pointerType === 'mouse') hovered = nodeOf(event.target)?.id;
      return;
    }
    const point = at(event, surface);
    pointers.set(event.pointerId, point);
    const pair = pointers.pair();
    if (pair) {
      capture(event);
      const { distance, middle } = spanOf(pair);
      if (spread > 0) onLook(zoomAt(viewport, distance / spread, middle, range));
      spread = distance;
      moved += 10;
      return;
    }
    if (last) {
      moved += Math.hypot(point.x - last.x, point.y - last.y);
      if (moved > 4) capture(event);
      onLook(panBy(viewport, point.x - last.x, point.y - last.y));
    }
    last = point;
  }

  function onpointerup(event: PointerEvent): void {
    pointers.delete(event.pointerId);
    last = pointers.first();
    if (pointers.size > 0 || moved > 4 || event.type === 'pointercancel') return;
    onSelect(nodeUnder(event));
  }

  function wheel(surface: SVGSVGElement) {
    const onWheel = (event: WheelEvent): void => {
      event.preventDefault();
      onLook(
        zoomAt(viewport, wheelFactor(event.deltaY, event.deltaMode), at(event, surface), range),
      );
    };
    surface.addEventListener('wheel', onWheel, { passive: false });
    return () => {
      surface.removeEventListener('wheel', onWheel);
    };
  }

  function named(node: GraphNode): boolean {
    if (near) return near.has(node.id);
    return (
      viewport.zoom >= 0.9 ||
      node.degree >= 4 ||
      node.kind === 'board' ||
      node.kind === 'wiki' ||
      node.kind === 'course'
    );
  }
</script>

<svg
  role="img"
  aria-label={m.graph_picture({ nodes: graph.nodes.length, edges: graph.edges.length })}
  data-testid="graph-picture"
  class="h-full w-full touch-none select-none"
  bind:clientWidth={width}
  bind:clientHeight={height}
  {@attach wheel}
  {onpointerdown}
  {onpointermove}
  {onpointerup}
  onpointercancel={onpointerup}
  onpointerleave={() => {
    hovered = undefined;
  }}
  ondblclick={(event: MouseEvent) => {
    const node = nodeUnder(event);
    if (node) onOpen(node);
  }}
>
  <g transform="translate({viewport.x} {viewport.y}) scale({viewport.zoom})">
    <!-- Two relation properties may relate the same two cards in different ways: one edge each. -->
    {#each graph.edges as edge (`${edge.sourceId}>${edge.targetId}:${edge.kind}:${edge.relationKind ?? ''}`)}
      {@const from = positions.get(edge.sourceId)}
      {@const to = positions.get(edge.targetId)}
      {#if from && to}
        {@const lit =
          near?.has(edge.sourceId) &&
          near.has(edge.targetId) &&
          (edge.sourceId === focus || edge.targetId === focus)}
        <line
          x1={from.x}
          y1={from.y}
          x2={to.x}
          y2={to.y}
          data-edge={`${edge.sourceId}>${edge.targetId}`}
          data-lit={lit ? '' : undefined}
          class="transition-opacity"
          style:stroke={lit ? 'var(--primary)' : 'var(--muted-foreground)'}
          style:opacity={lit ? 1 : near ? 0.1 : 0.4}
          stroke-width={(lit ? 2 : 1) / viewport.zoom}
          stroke-dasharray={edge.kind === 'card_relation'
            ? `${4 / viewport.zoom} ${3 / viewport.zoom}`
            : undefined}
        />
      {/if}
    {/each}
    {#each graph.nodes as node (node.id)}
      {@const place = positions.get(node.id)}
      {#if place}
        {@const radius = nodeRadius(node)}
        <g
          transform="translate({place.x} {place.y})"
          data-node-id={node.id}
          data-testid="graph-node"
          data-kind={node.kind}
          data-dim={near && !near.has(node.id) ? '' : undefined}
          data-selected={node.id === selected ? '' : undefined}
          class="cursor-pointer transition-opacity"
          style:opacity={near && !near.has(node.id) ? 0.2 : undefined}
        >
          <circle
            r={radius}
            style:fill={FILLS[node.kind]}
            style:stroke="var(--foreground)"
            stroke-opacity={node.id === selected ? 1 : 0.5}
            stroke-width={(node.id === selected ? 3 : 1) / viewport.zoom}
          />
          {#if named(node)}
            <text
              y={radius + 12 / viewport.zoom}
              text-anchor="middle"
              style:fill="var(--foreground)"
              style:stroke="var(--background)"
              paint-order="stroke"
              font-size={12 / viewport.zoom}
              stroke-width={3 / viewport.zoom}
            >
              {node.title || m['KanbanCard.untitled']()}
            </text>
          {/if}
        </g>
      {/if}
    {/each}
  </g>
</svg>
