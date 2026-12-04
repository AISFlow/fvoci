/**
 * The knowledge graph drawn (lib/features/graph/GraphPicture.svelte): two
 * card relations of different kinds between the same two cards are two
 * lines, beside a body link of the same pair, and the picture is drawn again
 * when another answer comes.
 */
import { cleanup, render } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import GraphPicture from '$lib/features/graph/GraphPicture.svelte';
import type { GraphNode, WorkspaceGraph } from '$lib/state/graph-types.ts';

/** jsdom measures nothing: the picture is given its size. */
class NoResize {
  observe = vi.fn();
  unobserve = vi.fn();
  disconnect = vi.fn();
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const card = (id: string, title: string): GraphNode => ({
  id,
  kind: 'card',
  title,
  containerId: 'board',
  containerTitle: 'Board',
  containerKind: 'board',
  degree: 3,
});

describe('the graph drawn', () => {
  it('draws two relations of different kinds between the same two cards, and draws again', async () => {
    vi.stubGlobal('ResizeObserver', NoResize);
    const graph: WorkspaceGraph = {
      nodes: [card('a', 'Design'), card('b', 'Build')],
      edges: [
        { sourceId: 'b', targetId: 'a', kind: 'card_relation', relationKind: 'fs' },
        { sourceId: 'b', targetId: 'a', kind: 'card_relation', relationKind: 'ss' },
        { sourceId: 'b', targetId: 'a', kind: 'body_link' },
      ],
      truncated: false,
    };
    const props = {
      graph,
      positions: new Map([
        ['a', { x: 0, y: 0 }],
        ['b', { x: 120, y: 40 }],
      ]),
      viewport: { x: 0, y: 0, zoom: 1 },
      range: { min: 0.1, max: 4 },
      selected: undefined,
      width: 400,
      height: 300,
      onLook: vi.fn(),
      onSelect: vi.fn(),
      onOpen: vi.fn(),
    };
    const { container, rerender } = render(GraphPicture, { props });
    expect(container.querySelectorAll('line')).toHaveLength(3);
    expect(container.querySelectorAll('[data-testid="graph-node"]')).toHaveLength(2);

    // Another answer: the first relation goes, a card comes and the other relation stays.
    await rerender({
      ...props,
      positions: new Map([...props.positions, ['c', { x: 240, y: 80 }]]),
      graph: {
        ...graph,
        nodes: [...graph.nodes, card('c', 'Ship')],
        edges: [...graph.edges.slice(1), { sourceId: 'c', targetId: 'b', kind: 'body_link' }],
      },
    });
    expect(container.querySelectorAll('line')).toHaveLength(3);
    expect(container.querySelectorAll('[data-testid="graph-node"]')).toHaveLength(3);
  });
});
