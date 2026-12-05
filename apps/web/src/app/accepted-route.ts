/**
 * Where an accepted invitation leads: into its workspace, or for a guest to
 * the board, wiki, or course they were invited to.
 */
import { assertNeverContainerKind } from '$lib/logic/wire.ts';
import type { AcceptedInvitation } from '$lib/state/backend.ts';

import type { Route } from './router.svelte.ts';

export function acceptedRoute(accepted: AcceptedInvitation): Route {
  const { workspaceId, containerId, containerKind } = accepted;
  if (!containerId) return { kind: 'workspace', workspaceId };
  const kind = containerKind ?? 'board';
  switch (kind) {
    case 'board':
      return { kind: 'board', workspaceId, boardId: containerId };
    case 'wiki':
      return { kind: 'wiki', workspaceId, wikiId: containerId };
    case 'course':
      return { kind: 'course', workspaceId, courseId: containerId };
    case 'diary':
      return { kind: 'diary', workspaceId, diaryId: containerId };
    case 'trip':
      return { kind: 'trip', workspaceId, tripId: containerId };
    default:
      return assertNeverContainerKind(kind);
  }
}
