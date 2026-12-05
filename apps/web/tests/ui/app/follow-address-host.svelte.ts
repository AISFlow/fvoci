/** Runs `followAddress` inside a `$effect.root` for headless Vitest tests. */
import type { Workspace } from '$lib/state/workspace.svelte.ts';

import { followAddress } from '../../../src/app/address.svelte.ts';
import type { Router } from '../../../src/app/router.svelte.ts';

export function mountFollowAddress(router: Router, workspace: Workspace): () => void {
  return $effect.root(() => {
    followAddress(
      () => router,
      () => workspace,
    );
  });
}
