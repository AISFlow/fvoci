/**
 * The knowledge graph of a workspace (`getWorkspaceGraph`): the boards,
 * wikis and courses the reader reads there, their cards, pages and units, and
 * what links them: what a body names, and what a card relation says. Nothing
 * of a container the reader does not read is in it, and no diary ever is.
 */

/** What a node is. */
export type GraphNodeKind = 'board' | 'card' | 'wiki' | 'page' | 'course' | 'unit';

/** Every kind of node, in the order a filter lists them. */
export const GRAPH_NODE_KINDS: readonly GraphNodeKind[] = [
  'board',
  'card',
  'wiki',
  'page',
  'course',
  'unit',
];

export interface GraphNode {
  readonly id: string;
  readonly kind: GraphNodeKind;
  readonly title: string;
  /** The container it is of; a container's own. */
  readonly containerId: string;
  readonly containerTitle: string;
  readonly containerKind: 'board' | 'wiki' | 'course';
  /** How many edges of the graph it is an end of. */
  readonly degree: number;
}

export interface GraphEdge {
  readonly sourceId: string;
  readonly targetId: string;
  /** A body that names a block (`body_link`), or a card relation (`card_relation`). */
  readonly kind: 'body_link' | 'card_relation';
  /** The kind of a card relation: which end of one card waits for which of the other. */
  readonly relationKind?: 'fs' | 'ss' | 'ff' | 'sf';
}

export interface WorkspaceGraph {
  readonly nodes: readonly GraphNode[];
  readonly edges: readonly GraphEdge[];
  /** Whether there was more than the limit let in. */
  readonly truncated: boolean;
}

/** The server's default and greatest number of nodes. */
export const GRAPH_DEFAULT_LIMIT = 250;
export const GRAPH_MAX_LIMIT = 500;

/** What of the graph is asked for: every kind where none is named. */
export interface GraphQuery {
  readonly kinds?: readonly GraphNodeKind[];
  /** The board, wiki or course the graph is about: its blocks and what links to them. */
  readonly containerId?: string;
  readonly limit?: number;
}

export interface WorkspaceGraphs {
  /**
   * The graph of the workspace as the reader reads it. A container that is
   * not there, or not read, is 404, as is the reader's own space.
   */
  read(workspaceId: string, query: GraphQuery, signal?: AbortSignal): Promise<WorkspaceGraph>;
}

/** Where a backend reads graphs from; none through a public link. */
export interface GraphOfBackend {
  readonly graph: WorkspaceGraphs | undefined;
}
