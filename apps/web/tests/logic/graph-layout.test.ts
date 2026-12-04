/**
 * The knowledge graph's screen, without a screen (lib/features/graph): the
 * layout gives the same graph the same picture and keeps a container's nodes
 * together, the chips ask for their kinds, a search finds the node meant, and
 * the summary lists what links each way.
 */
import { describe, expect, it } from 'vitest';

import { containersOf, kindsOf, linksOf, searchNode } from '$lib/features/graph/graph.ts';
import { hashUnit, layoutGraph, neighborhood, nodeRadius } from '$lib/features/graph/layout.ts';
import type { Point } from '$lib/logic/viewport.ts';
import type { GraphEdge, GraphNode } from '$lib/state/graph-types.ts';

function node(
  id: string,
  containerId: string,
  kind: GraphNode['kind'] = 'card',
  degree = 0,
): GraphNode {
  const containerKind =
    kind === 'page' || kind === 'wiki'
      ? 'wiki'
      : kind === 'unit' || kind === 'course'
        ? 'course'
        : 'board';
  return {
    id,
    kind,
    title: `${id} title`,
    containerId,
    containerTitle: containerId,
    containerKind,
    degree,
  };
}

const link = (sourceId: string, targetId: string): GraphEdge => ({
  sourceId,
  targetId,
  kind: 'body_link',
});

function distance(a: Point | undefined, b: Point | undefined): number {
  if (!a || !b) throw new Error('not laid out');
  return Math.hypot(a.x - b.x, a.y - b.y);
}

/** Two boards of five cards each, and one link across. */
function twoGroups(): { nodes: GraphNode[]; edges: GraphEdge[] } {
  const nodes = [
    node('a', 'a', 'board', 5),
    node('b', 'b', 'board', 5),
    ...[1, 2, 3, 4, 5].map((at) => node(`a${String(at)}`, 'a')),
    ...[1, 2, 3, 4, 5].map((at) => node(`b${String(at)}`, 'b')),
  ];
  const edges = [
    ...[1, 2, 3, 4, 5].map((at) => link('a', `a${String(at)}`)),
    ...[1, 2, 3, 4, 5].map((at) => link('b', `b${String(at)}`)),
    link('a1', 'b1'),
  ];
  return { nodes, edges };
}

describe('the layout of a knowledge graph', () => {
  it('lays the same graph out the same way every time, every coordinate finite', () => {
    const { nodes, edges } = twoGroups();
    const first = layoutGraph(nodes, edges);
    expect(layoutGraph(nodes, edges)).toEqual(first);
    expect(first.size).toBe(nodes.length);
    for (const point of first.values()) {
      expect(Number.isFinite(point.x) && Number.isFinite(point.y)).toBe(true);
    }
  });

  it("keeps a container's nodes nearer each other than to another container's", () => {
    const { nodes, edges } = twoGroups();
    const laid = layoutGraph(nodes, edges);
    const within = distance(laid.get('a2'), laid.get('a3'));
    const across = distance(laid.get('a2'), laid.get('b3'));
    expect(within).toBeLessThan(across);
  });

  it('pushes apart nodes that start in one place, and ignores an edge of a node not there', () => {
    const nodes = [node('x', 'c'), node('y', 'c')];
    const laid = layoutGraph(nodes, [link('x', 'gone'), link('x', 'x')]);
    expect(distance(laid.get('x'), laid.get('y'))).toBeGreaterThan(10);
  });

  it('starts each node where its identifier says, in [0, 1)', () => {
    expect(hashUnit('abc')).toBe(hashUnit('abc'));
    expect(hashUnit('abc')).not.toBe(hashUnit('abd'));
    for (const text of ['', 'a', '한글', 'x'.repeat(200)]) {
      expect(hashUnit(text)).toBeGreaterThanOrEqual(0);
      expect(hashUnit(text)).toBeLessThan(1);
    }
  });

  it("lights a node's neighbors, and draws the most linked the largest, within bounds", () => {
    const { edges } = twoGroups();
    expect([...neighborhood(edges, 'a1')].sort()).toEqual(['a', 'a1', 'b1']);
    expect(nodeRadius({ kind: 'card', degree: 0 })).toBeLessThan(
      nodeRadius({ kind: 'card', degree: 9 }),
    );
    expect(nodeRadius({ kind: 'card', degree: 10_000 })).toBe(
      nodeRadius({ kind: 'card', degree: 1_000_000 }),
    );
    expect(nodeRadius({ kind: 'board', degree: 0 })).toBeGreaterThan(
      nodeRadius({ kind: 'card', degree: 0 }),
    );
  });
});

describe('what the screen of the graph asks and finds', () => {
  it('asks for every kind with "all", and for a container with what is on it otherwise', () => {
    expect(kindsOf('all')).toBeUndefined();
    expect(kindsOf('boards')).toEqual(['board', 'card']);
    expect(kindsOf('wikis')).toEqual(['wiki', 'page']);
    expect(kindsOf('learning')).toEqual(['course', 'unit']);
  });

  it('finds the title said whole first, then one it begins, then one that has it, without case', () => {
    const nodes = [
      { ...node('1', 'c'), title: 'Roadmap notes' },
      { ...node('2', 'c'), title: 'Map' },
      { ...node('3', 'c'), title: 'Mapping' },
      { ...node('4', 'c'), title: '한글 문서' },
    ];
    expect(searchNode(nodes, ' map ')?.id).toBe('2');
    expect(searchNode(nodes, 'MAPP')?.id).toBe('3');
    expect(searchNode(nodes, 'notes')?.id).toBe('1');
    expect(searchNode(nodes, '한글'.normalize('NFD'))?.id).toBe('4');
    expect(searchNode(nodes, '   ')).toBeUndefined();
    expect(searchNode(nodes, 'nothing')).toBeUndefined();
  });

  it('lists what links to a node and what it links to, each once, the most linked first', () => {
    const nodes = [node('x', 'c', 'card', 1), node('y', 'c', 'card', 3), node('z', 'c', 'card', 2)];
    const edges: GraphEdge[] = [
      link('z', 'x'),
      link('y', 'x'),
      { sourceId: 'y', targetId: 'x', kind: 'card_relation', relationKind: 'fs' },
      link('x', 'z'),
    ];
    const { incoming, outgoing } = linksOf(nodes, edges, 'x');
    expect(incoming.map((each) => each.id)).toEqual(['y', 'z']);
    expect(outgoing.map((each) => each.id)).toEqual(['z']);
  });

  it('offers the containers to center on, by title', () => {
    const nodes = [
      node('w', 'w', 'wiki'),
      node('c1', 'b'),
      { ...node('b', 'b', 'board'), title: 'A board' },
    ];
    expect(containersOf(nodes).map((each) => each.id)).toEqual(['b', 'w']);
  });
});
