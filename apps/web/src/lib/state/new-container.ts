/** What the window of new things asks once, for any kind, and making one from a template. */
import type { Container, ContainerPatch, ContainerVisibility } from '../logic/wire.ts';

import type { Workspace } from './workspace.svelte.ts';

/** The kinds a new thing can be made as, each from one press. */
export type NewKind = 'board' | 'wiki' | 'course' | 'diary' | 'trip';

/**
 * What can be made in the workspace shown, in the order it is offered: what
 * its backend has, and a diary in the reader's own space (`alone`) alone. A
 * trip is offered by the picker only (`TemplatePicker`), so that its words are
 * not carried by the empty workspace's start nor by the first board.
 */
export function newKinds(workspace: Workspace, alone: boolean): NewKind[] {
  return [
    'board',
    ...(workspace.backend.wiki ? (['wiki'] as const) : []),
    ...(workspace.backend.course ? (['course'] as const) : []),
    ...(alone && workspace.backend.diary ? (['diary'] as const) : []),
  ];
}

/** A title (empty: the kind's own untitled name) and, in a shared space, who finds it. */
export interface ContainerDraft {
  title: string;
  visibility: ContainerVisibility;
  /** A trip read from this `.xlsx` workbook, for a trip. */
  file?: File | undefined;
  /** A board made in the browser from one of its own templates (`state/rnr-board.ts`). */
  template?: 'academic-rnr' | undefined;
}

/**
 * Copies a template into the workspace shown and gives the copy the draft's
 * title (when one was typed) and visibility. The copy stands even if that
 * change is refused (told).
 */
export async function createFromTemplate(
  workspace: Workspace,
  templateId: string,
  draft: ContainerDraft,
): Promise<Container | undefined> {
  const made = await workspace.duplicateContainer(templateId);
  if (!made) return undefined;
  const patch: ContainerPatch = {};
  if (draft.title && draft.title !== made.title) patch.title = draft.title;
  if (draft.visibility !== made.visibility) patch.visibility = draft.visibility;
  if (patch.title === undefined && patch.visibility === undefined) return made;
  try {
    const updated = await workspace.backend.patchContainer(made.id, patch);
    workspace.receiveContainer(updated);
    return updated;
  } catch (error) {
    workspace.report('save', error);
    return made;
  }
}
