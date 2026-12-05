/** What a shown component does by the state, for the tests of what it follows. */
import { flushSync } from 'svelte';

import { followDeviceTimeZone } from '$lib/state/time-zone-sync.svelte.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

/** `followDeviceTimeZone` as a component that is shown calls it, until the function given back is called. */
export function shownFollowingDeviceTimeZone(workspace: Workspace): () => void {
  const stop = $effect.root(() => {
    followDeviceTimeZone(() => workspace);
  });
  flushSync();
  return stop;
}
