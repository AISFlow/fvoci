/**
 * A part of a board's share dialog that another feature draws: the board's
 * intake forms. The workspace shell (`src/app`) provides it, as a snippet, so
 * that the dialog does not import that feature; outside the shell there is
 * none, and the dialog draws nothing in its place.
 */
import { createContext, type Snippet } from 'svelte';

import type { Container } from '$lib/logic/wire.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

/** What the part is drawn for: the board an admin shares, in its workspace. */
export interface BoardShareSection {
  readonly workspace: Workspace;
  readonly board: Container;
}

const [getSection, setSection, hasSection] = createContext<Snippet<[BoardShareSection]>>();

/**
 * The board whose part is drawn: a board that is no template, for a reader who
 * `manages` its sharing (its admin, outside the own space).
 */
export function sectionBoard(
  container: Container | undefined,
  manages: boolean,
): Container | undefined {
  return manages && container?.kind === 'board' && !container.isTemplate ? container : undefined;
}

/** Gives the share dialogs inside the caller `section` to draw for a board. */
export function provideBoardShareSection(section: Snippet<[BoardShareSection]>): void {
  setSection(section);
}

/** The part to draw for a board, if the shell provided one. */
export function boardShareSection(): Snippet<[BoardShareSection]> | undefined {
  return hasSection() ? getSection() : undefined;
}
