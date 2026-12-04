/**
 * The boards, wikis, courses, trips and diaries the search offers to go to
 * at once ("바로 가기"): before anything is typed, the first of those the
 * reader has, in the order the sidebar has them; then those whose title
 * holds what was typed, whatever its case or width (`foldCase`), the ones
 * whose title starts with it first. Hidden ones and open ones not yet joined
 * are found too: the search of the sidebar that this replaces found them.
 */
import { foldCase } from './text.ts';

/** How many are offered before anything is typed. */
export const JUMPS_SHOWN = 5;
/** How many are offered for what is typed. */
export const JUMPS_FOUND = 10;

interface Jumpable {
  id: string;
  isTemplate: boolean;
  deletedAt?: number | undefined;
}

/**
 * The reader's stars the search offers at its head: all of them before
 * anything is typed, then the first `JUMPS_SHOWN` whose title holds it.
 */
export function favoriteJumps<T>(
  favorites: readonly T[],
  query: string,
  titleOf: (favorite: T) => string,
): T[] {
  const words = foldCase(query.trim());
  if (words === '') return [...favorites];
  return favorites
    .filter((favorite) => foldCase(titleOf(favorite)).includes(words))
    .slice(0, JUMPS_SHOWN);
}

/** Those to go to for `query`, out of `containers` in the sidebar's order, each once. */
export function searchJumps<T extends Jumpable>(
  containers: readonly T[],
  query: string,
  titleOf: (container: T) => string,
): T[] {
  const words = foldCase(query.trim());
  const seen = new Set<string>();
  const live = containers.filter((container) => {
    if (container.isTemplate || container.deletedAt !== undefined || seen.has(container.id)) {
      return false;
    }
    seen.add(container.id);
    return true;
  });
  if (words === '') return live.slice(0, JUMPS_SHOWN);
  const starts: T[] = [];
  const holds: T[] = [];
  for (const container of live) {
    const title = foldCase(titleOf(container));
    if (title.startsWith(words)) starts.push(container);
    else if (title.includes(words)) holds.push(container);
  }
  return [...starts, ...holds].slice(0, JUMPS_FOUND);
}

interface Found {
  id: string;
  workspaceId: string;
}

/**
 * What the backend's search of boards found that is not offered already
 * (`shown`), each once: the boards of other workspaces, and those of this
 * one whose title has the words in another order, as this workspace has them
 * (renamed since the server answered; one it no longer has is left out).
 */
export function moreJumps<T extends Found>(
  found: readonly T[],
  shown: ReadonlySet<string>,
  here: { readonly id: string | undefined; readonly containers: readonly T[] },
): T[] {
  const more = new Map<string, T>();
  for (const board of found) {
    if (shown.has(board.id) || more.has(board.id)) continue;
    if (board.workspaceId !== here.id) {
      more.set(board.id, board);
      continue;
    }
    const known = here.containers.find((one) => one.id === board.id);
    if (known) more.set(board.id, known);
  }
  return [...more.values()];
}
