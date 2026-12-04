/**
 * Where the nodes of a knowledge graph are drawn: a force layout that always
 * gives the same graph the same picture. Each container's nodes start around
 * a center of their own, the larger groups nearer the middle; then for a
 * fixed number of rounds every node pushes the others away, every edge pulls
 * its ends together, and each node is drawn to its group's center, by less
 * each round. Nothing random: where a node starts follows from its
 * identifier.
 */
import type { Point } from '$lib/logic/viewport.ts';
import type { GraphEdge, GraphNode } from '$lib/state/graph-types.ts';

/** How far apart two nodes linked by an edge would rather be. */
const EDGE_LENGTH = 70;
/** How far apart the centers of the groups of two containers start. */
const GROUP_SPACING = 220;
/** The rounds of the layout: enough for 500 nodes to settle, few enough to take no time. */
export const LAYOUT_ROUNDS = 90;
/** Nodes further apart than this do not push each other. */
const REACH = 400;

/** A number in `[0, 1)` from the text: the same text, the same number. */
export function hashUnit(text: string): number {
  let hash = 0x811c9dc5;
  for (let index = 0; index < text.length; index += 1) {
    hash ^= text.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0) / 0x1_0000_0000;
}

/** The centers of the groups: the largest first, outwards along a spiral of the golden angle. */
function groupCenters(nodes: readonly GraphNode[]): Map<string, Point> {
  const sizes = new Map<string, number>();
  for (const node of nodes) sizes.set(node.containerId, (sizes.get(node.containerId) ?? 0) + 1);
  const order = [...sizes.entries()].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1));
  const golden = Math.PI * (3 - Math.sqrt(5));
  return new Map(
    order.map(([id], index) => {
      const radius = GROUP_SPACING * Math.sqrt(index);
      return [id, { x: Math.cos(index * golden) * radius, y: Math.sin(index * golden) * radius }];
    }),
  );
}

interface Body {
  x: number;
  y: number;
  dx: number;
  dy: number;
  readonly id: string;
  readonly home: Point;
}

/** Every node pushes every other within reach away. */
function repel(bodies: readonly Body[], strength: number): void {
  bodies.forEach((a, i) => {
    for (let j = i + 1; j < bodies.length; j += 1) {
      const b = bodies[j];
      if (b === undefined) continue;
      let x = a.x - b.x;
      let y = a.y - b.y;
      let distance = Math.hypot(x, y);
      if (distance > REACH) continue;
      if (distance < 0.01) {
        // Two in one place: apart along a direction that follows from where they are in the list.
        x = Math.cos(i + j);
        y = Math.sin(i + j);
        distance = 0.01;
      }
      const push = strength / (distance * distance);
      a.dx += (x / distance) * push;
      a.dy += (y / distance) * push;
      b.dx -= (x / distance) * push;
      b.dy -= (y / distance) * push;
    }
  });
}

/** Every edge pulls its ends towards being `EDGE_LENGTH` apart. */
function attract(bodies: readonly Body[], ends: readonly [number, number][]): void {
  for (const [from, to] of ends) {
    const a = bodies[from];
    const b = bodies[to];
    if (a === undefined || b === undefined) continue;
    const x = b.x - a.x;
    const y = b.y - a.y;
    const distance = Math.max(0.01, Math.hypot(x, y));
    const pull = (distance - EDGE_LENGTH) * 0.05;
    a.dx += (x / distance) * pull;
    a.dy += (y / distance) * pull;
    b.dx -= (x / distance) * pull;
    b.dy -= (y / distance) * pull;
  }
}

/** Where each node of the graph is drawn, by its identifier. */
export function layoutGraph(
  nodes: readonly GraphNode[],
  edges: readonly GraphEdge[],
  rounds = LAYOUT_ROUNDS,
): Map<string, Point> {
  const centers = groupCenters(nodes);
  const bodies: Body[] = nodes.map((node) => {
    const home = centers.get(node.containerId) ?? { x: 0, y: 0 };
    const angle = hashUnit(node.id) * Math.PI * 2;
    const radius = 20 + hashUnit(`${node.id}:r`) * 60;
    return {
      x: home.x + Math.cos(angle) * radius,
      y: home.y + Math.sin(angle) * radius,
      dx: 0,
      dy: 0,
      id: node.id,
      home,
    };
  });
  const index = new Map(nodes.map((node, at) => [node.id, at]));
  const ends = edges.flatMap((edge): [number, number][] => {
    const from = index.get(edge.sourceId);
    const to = index.get(edge.targetId);
    return from === undefined || to === undefined || from === to ? [] : [[from, to]];
  });
  for (let round = 0; round < rounds; round += 1) {
    const heat = 1 - round / rounds;
    for (const body of bodies) {
      body.dx = (body.home.x - body.x) * 0.02;
      body.dy = (body.home.y - body.y) * 0.02;
    }
    repel(bodies, 1800);
    attract(bodies, ends);
    const step = 12 * heat + 0.5;
    for (const body of bodies) {
      const length = Math.hypot(body.dx, body.dy);
      if (length === 0) continue;
      const move = Math.min(length, step);
      body.x += (body.dx / length) * move;
      body.y += (body.dy / length) * move;
    }
  }
  return new Map(
    bodies.map((body) => [
      body.id,
      { x: Math.round(body.x * 10) / 10, y: Math.round(body.y * 10) / 10 },
    ]),
  );
}

/** The nodes an edge joins to `id`, and `id` itself. */
export function neighborhood(edges: readonly GraphEdge[], id: string): Set<string> {
  const near = new Set([id]);
  for (const edge of edges) {
    if (edge.sourceId === id) near.add(edge.targetId);
    if (edge.targetId === id) near.add(edge.sourceId);
  }
  return near;
}

/** How large a node is drawn: larger the more it is linked, within bounds. */
export function nodeRadius(node: Pick<GraphNode, 'kind' | 'degree'>): number {
  const base = node.kind === 'board' || node.kind === 'wiki' || node.kind === 'course' ? 9 : 5;
  return base + Math.min(10, Math.sqrt(node.degree) * 2);
}
