/**
 * The dialog of the workspace's people (`PeopleDialog.svelte`, which the
 * sidebar holds), opened from elsewhere in the shell too: the pane of a
 * workspace with nothing in it yet, a share dialog that found nobody to add.
 * The shell provides it (`AppShell.svelte`); outside it (a part on its own, in
 * a story) there is none, and nothing offers to open it.
 */
import { createContext } from 'svelte';

import { administers, isGuest, peopleOf } from '$lib/state/people.ts';
import { isOwnSpace } from '$lib/state/backend.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

export class PeopleOpener {
  /** The dialog of the people is open. */
  open = $state(false);
}

const [getOpener, setOpener, hasOpener] = createContext<PeopleOpener>();

/** The shell's opener, for every part inside it. */
export function providePeopleOpener(): PeopleOpener {
  return setOpener(new PeopleOpener());
}

/** The shell's opener, or `undefined` outside the shell. */
export function peopleOpener(): PeopleOpener | undefined {
  return hasOpener() ? getOpener() : undefined;
}

/**
 * Whether the reader may invite people to the workspace shown: its
 * administrator, in a shared workspace whose backend has people.
 */
export function invitesPeople(workspace: Workspace): boolean {
  return (
    peopleOf(workspace) !== undefined &&
    administers(workspace) &&
    !isGuest(workspace) &&
    !isOwnSpace(workspace.info)
  );
}
