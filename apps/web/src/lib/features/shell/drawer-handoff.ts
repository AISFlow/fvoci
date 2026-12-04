/**
 * What waits for the phone's drawer to close before it opens something over
 * the page (the search, the settings): it is done once the drawer's entry of
 * the history has gone (`afterOwnSteps`, after the drawer's effect has asked
 * for that), and at once where the drawer had no entry yet. One waits at a
 * time: a newer one gives up the one before, and so does `cancel` (Escape,
 * the drawer opened again, the shell gone).
 */
import { tick } from 'svelte';

import { afterOwnSteps } from '$lib/layout/back.svelte.ts';

export class DrawerHandoff {
  #cancel: (() => void) | undefined;

  /** Whether something waits for the drawer. */
  get pending(): boolean {
    return this.#cancel !== undefined;
  }

  /** Closes the drawer (`close`), then does `then` once its entry of the history is gone. */
  start(close: () => void, then: () => void): void {
    this.cancel();
    let cancelled = false;
    const cancel = (): void => {
      cancelled = true;
      if (this.#cancel === cancel) this.#cancel = undefined;
    };
    this.#cancel = cancel;
    close();
    // The drawer's effect runs in this tick, and asks the history to go back.
    void tick().then(() => {
      if (cancelled) return;
      afterOwnSteps(() => {
        if (cancelled) return;
        cancel();
        then();
      });
    });
  }

  /** Gives up what waits; whether something did. */
  cancel(): boolean {
    const cancel = this.#cancel;
    cancel?.();
    return cancel !== undefined;
  }
}
