/** Reactive host for `nameWindow` (`layout/window-title.svelte.ts`) in unit tests. */
import { nameWindow } from '$lib/layout/window-title.svelte.ts';

export interface TitleHost {
  parts: readonly (string | undefined)[];
  destroy: () => void;
}

export function mountTitleHost(initial: readonly (string | undefined)[]): TitleHost {
  let parts = $state.raw<readonly (string | undefined)[]>(initial);
  const destroy = $effect.root(() => {
    nameWindow(() => parts);
  });
  return {
    get parts() {
      return parts;
    },
    set parts(next: readonly (string | undefined)[]) {
      parts = next;
    },
    destroy,
  };
}
