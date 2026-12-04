/**
 * What the screen of the knowledge graph asks for and what it does with the
 * answer: the kinds each filter chip asks for, which node a search finds,
 * and what links to a node.
 */
import type { GraphEdge, GraphNode, GraphNodeKind } from '$lib/state/graph-types.ts';

/** The filter chips: everything, boards and their cards, wikis and pages, courses and units. */
export type GraphFilter = 'all' | 'boards' | 'wikis' | 'learning';

export const GRAPH_FILTERS: readonly GraphFilter[] = ['all', 'boards', 'wikis', 'learning'];

/** The kinds of node a filter asks the server for; all of them, where none is named. */
export function kindsOf(filter: GraphFilter): GraphNodeKind[] | undefined {
  switch (filter) {
    case 'boards':
      return ['board', 'card'];
    case 'wikis':
      return ['wiki', 'page'];
    case 'learning':
      return ['course', 'unit'];
    default:
      return undefined;
  }
}

/** Text as a search compares it: composed alike, without case. */
function folded(text: string): string {
  return text.normalize('NFC').toLocaleLowerCase();
}

/**
 * The node a search finds: one whose title is the text, else the first that
 * begins with it, else the first that has it, by the order of the graph (the
 * most linked first). Nothing for empty text.
 */
export function searchNode(nodes: readonly GraphNode[], text: string): GraphNode | undefined {
  const wanted = folded(text.trim());
  if (wanted === '') return undefined;
  const titles = nodes.map((node) => folded(node.title));
  const at =
    [
      titles.indexOf(wanted),
      titles.findIndex((title) => title.startsWith(wanted)),
      titles.findIndex((title) => title.includes(wanted)),
    ].find((index) => index >= 0) ?? -1;
  return nodes[at];
}

/** What links to a node and what it links to, each once, the most linked first. */
export function linksOf(
  nodes: readonly GraphNode[],
  edges: readonly GraphEdge[],
  id: string,
): { incoming: GraphNode[]; outgoing: GraphNode[] } {
  const byId = new Map(nodes.map((node) => [node.id, node]));
  const ends = (pick: (edge: GraphEdge) => string | undefined) =>
    [...new Set(edges.flatMap((edge) => pick(edge) ?? []))]
      .flatMap((other) => byId.get(other) ?? [])
      .sort((a, b) => b.degree - a.degree || a.title.localeCompare(b.title));
  return {
    incoming: ends((edge) => (edge.targetId === id ? edge.sourceId : undefined)),
    outgoing: ends((edge) => (edge.sourceId === id ? edge.targetId : undefined)),
  };
}

/** The containers of the graph, to center it on one: by title. */
export function containersOf(nodes: readonly GraphNode[]): GraphNode[] {
  return nodes
    .filter((node) => node.kind === 'board' || node.kind === 'wiki' || node.kind === 'course')
    .sort((a, b) => a.title.localeCompare(b.title) || (a.id < b.id ? -1 : 1));
}
