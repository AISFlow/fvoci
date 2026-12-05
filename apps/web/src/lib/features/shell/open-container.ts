/**
 * What the sidebar knows of the container on the page, from its store: the
 * open board's, or the wiki's, course's or trip's the workspace holds as its
 * `activeContainer`. Of the others the server has the say.
 */
import type { Workspace } from '$lib/state/workspace.svelte.ts';

export interface OpenContainer {
  /** The reader may delete it (a diary of theirs always). */
  readonly canDelete: boolean;
  /** Open, and the reader not on it: its menu has nothing that copies it out. */
  readonly joinable: boolean;
}

/** What the store of the container `containerId`, on the page, says the reader may do. */
export function openContainerOf(
  workspace: Pick<Workspace, 'board' | 'activeContainer' | 'containers'>,
  containerId: string | undefined,
): OpenContainer {
  if (containerId === undefined) return { canDelete: false, joinable: false };
  const board = workspace.board?.boardId === containerId ? workspace.board : undefined;
  const active = workspace.activeContainer;
  const store =
    (active?.kind === 'wiki' && active.wikiId === containerId) ||
    (active?.kind === 'course' && active.courseId === containerId) ||
    (active?.kind === 'trip' && active.tripId === containerId)
      ? active
      : undefined;
  const diary = workspace.containers.some((one) => one.id === containerId && one.kind === 'diary');
  return {
    canDelete: board?.canDelete === true || store?.canDelete === true || diary,
    joinable: board?.joinable === true || store?.joinable === true,
  };
}
