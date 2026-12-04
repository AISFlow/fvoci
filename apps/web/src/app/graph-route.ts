/** Where opening a node of the knowledge graph goes. */
import type { GraphNode } from '$lib/state/graph-types.ts';

import { ANY_VIEW, type Route } from './router.svelte.ts';

/** Where opening the node goes: its container, or the card, page or unit in it. */
export function routeOf(workspaceId: string, node: GraphNode): Route {
  switch (node.kind) {
    case 'board':
      return { kind: 'board', workspaceId, boardId: node.id };
    case 'card':
      return {
        kind: 'board',
        workspaceId,
        boardId: node.containerId,
        viewId: ANY_VIEW,
        cardId: node.id,
      };
    case 'wiki':
      return { kind: 'wiki', workspaceId, wikiId: node.id };
    case 'page':
      return { kind: 'wiki', workspaceId, wikiId: node.containerId, pageId: node.id };
    case 'course':
      return { kind: 'course', workspaceId, courseId: node.id };
    case 'unit':
      return { kind: 'course', workspaceId, courseId: node.containerId, unitId: node.id };
  }
}
