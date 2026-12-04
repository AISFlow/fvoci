/**
 * What keeps a dialog from closing at a touch: edits that are not saved yet, or
 * a secret shown this once (an API token, a calendar feed's address, the link
 * of an invitation) that was not copied. Closed by `Esc`, by a press outside,
 * by its close button or by "back", a dialog that holds one asks first
 * (`CloseGuardDialog.svelte`); what closes it on purpose (a save, a choice that
 * leads elsewhere) does not ask.
 *
 * On "back" the dialog stays and its entry in the history is put back; the
 * question has an entry of its own over it, so the next "back" answers the
 * question as "Cancel" does and the dialog keeps what it holds. Closed by
 * whatever way, the dialog takes the question with it.
 *
 * The dialog provides the guard (`provideCloseGuard`); what is inside it, at
 * any depth, says what it holds (`holdClose`) for as long as it is there.
 * Outside a guarded dialog, holding does nothing.
 */
import { createContext, onDestroy } from 'svelte';

import { closeOnBack } from '$lib/layout/back.svelte.ts';

/** Why a dialog asks before it closes. */
export type Held = 'unsaved' | 'secret';

/** What one part holds, asked at the moment of closing; `undefined` for nothing. */
export type Hold = () => Held | undefined;

export class CloseGuard {
  #holds: Hold[] = [];
  #proceed: (() => void) | undefined;
  /** The question is open. */
  asking = $state(false);
  /** What the question is about: the last one asked. */
  asked = $state<Held | undefined>(undefined);

  /** What keeps the dialog open now: a secret first, as it cannot be had again. */
  held(): Held | undefined {
    const reasons = this.#holds.map((hold) => hold());
    if (reasons.includes('secret')) return 'secret';
    return reasons.includes('unsaved') ? 'unsaved' : undefined;
  }

  /** Holds the dialog by `hold` until the returned function lets it go. */
  hold(hold: Hold): () => void {
    this.#holds.push(hold);
    return () => {
      this.#holds = this.#holds.filter((one) => one !== hold);
    };
  }

  /**
   * The dialog is about to close by `event` (`Esc`, a press outside): kept open
   * and asked about while something holds it, `close` once the reader says to.
   */
  intercept(event: Event, close: () => void): void {
    const held = this.held();
    if (held === undefined) return;
    event.preventDefault();
    this.#ask(held, close);
  }

  /** Closes by `close` (the dialog's own button), or asks first while something holds it. */
  close(close: () => void): void {
    const held = this.held();
    if (held === undefined) close();
    else this.#ask(held, close);
  }

  /** "Back" came to the dialog: it stays and asks (`true`) while something holds it; `close` once the reader says to. */
  stays(close: () => void): boolean {
    const held = this.held();
    if (held === undefined) return false;
    this.#ask(held, close);
    return true;
  }

  /** The dialog has closed: the question goes with it, and the closing it waited to do. */
  dismiss(): void {
    this.#proceed = undefined;
    this.asking = false;
  }

  /** The reader closes anyway. */
  leave(): void {
    const proceed = this.#proceed;
    this.#proceed = undefined;
    proceed?.();
  }

  #ask(held: Held, close: () => void): void {
    this.#proceed = close;
    this.asked = held;
    this.asking = true;
  }
}

const [getGuard, setGuard, hasGuard] = createContext<CloseGuard>();

/**
 * The guard of the dialog being made, for what is inside it, open while
 * `isOpen` and closed by `close`. It also gives the dialog its entry in the
 * history (`closeOnBack`): "back" closes it, or asks while something holds it.
 */
export function provideCloseGuard(isOpen: () => boolean, close: () => void): CloseGuard {
  const guard = setGuard(new CloseGuard());
  closeOnBack(isOpen, close, () => guard.stays(close));
  // Closed or gone by whatever way, the dialog leaves no question over nothing.
  $effect.pre(() => {
    if (!isOpen()) return;
    return () => {
      guard.dismiss();
    };
  });
  return guard;
}

/**
 * Holds the dialog this part is inside by `hold`, while the part is there.
 * Called as the part is made; outside a guarded dialog it does nothing.
 */
export function holdClose(hold: Hold): void {
  if (!hasGuard()) return;
  onDestroy(getGuard().hold(hold));
}
