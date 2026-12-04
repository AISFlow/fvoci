/**
 * Makes the back button (and the back gesture) close what is open instead of
 * leaving the page.
 *
 * Opening adds one entry to the history; going back removes it and closes the
 * thing. When the thing is closed some other way (its own button, a tap
 * outside), the entry is taken back out so that the next "back" does what the
 * person expects. Things opened on top of one another close in reverse order.
 *
 * Something that asks before it closes (a dialog holding what was typed) can
 * stay open when "back" comes to it: its entry is then put back, and what it
 * opens to ask has an entry of its own over it, which the next "back" closes.
 *
 * This is for what has no address of its own: the drawer, sheets. A card has
 * an address, and the router opens and closes it. The entries made here keep
 * the address they were made on, so the router sees no change in them.
 */

import { createContext } from 'svelte';

/** Asked as "back" comes to something open: `true` keeps it open, and its entry is put back. */
export type StaysOnBack = () => boolean;

/** One thing that is open: how it is closed, and whether its entry is in the history yet. */
interface Open {
  close: () => void;
  stays: StaysOnBack | undefined;
  entered: boolean;
}

interface LazyBackSlot {
  claim: (close: () => void, stays?: StaysOnBack) => Open | undefined;
}

const [getLazyBack, setLazyBack, hasLazyBack] = createContext<LazyBackSlot>();

const opened: Open[] = [];
/**
 * How many steps back of our own are on their way: asked for, their
 * `popstate` not here yet. Such a `popstate` closes nothing.
 */
let ownSteps = 0;
/**
 * What waits for those steps to arrive before it writes to the history, in
 * the order it was asked for.
 *
 * `history.back()` happens later, and an entry added in the meantime can be
 * counted from the wrong place: the browser may have fixed where the step
 * lands before it heard of the new entry. The step then goes one entry too
 * far, and the next thing to close takes the reader out of the card, or off
 * the page. So nothing of ours is written while a step of ours is under way.
 */
const OVERLAY_STEP = Symbol('overlay-step');
type WaitingStep = (() => void) & { [OVERLAY_STEP]?: true };
const waiting: WaitingStep[] = [];
/** How long writes wait for a step back at most, in milliseconds: a step that never arrives must not hold them for good. */
const WAIT_LIMIT = 2000;
let waitTimer: ReturnType<typeof setTimeout> | undefined;
let listening = false;
let draining = false;
// eslint-disable-next-line svelte/prefer-svelte-reactivity -- callback list, not rendered
const beforePushOverlay = new Set<() => void>();

const MARK = 'fvociOverlay';

/** Registers a hook run right before an overlay pushes its history entry onto the current entry. */
export function onBeforeOverlayPush(listener: () => void): () => void {
  beforePushOverlay.add(listener);
  return () => {
    beforePushOverlay.delete(listener);
  };
}

function ensureListening(): void {
  if (listening) return;
  window.addEventListener('popstate', onPopState);
  listening = true;
}

/** Whether a history state is one of the entries this file makes. */
export function isOverlayEntry(state: unknown): boolean {
  return typeof state === 'object' && state !== null && MARK in state;
}

/** The overlay stack depth recorded on a history state, or 0 when not an overlay entry. */
export function overlayDepth(state: unknown): number {
  if (typeof state !== 'object' || state === null || !(MARK in state)) return 0;
  const value = (state as Record<string, unknown>)[MARK];
  return typeof value === 'number' && Number.isInteger(value) && value > 0 ? value : 1;
}

function onWaitTimeout(): void {
  waitTimer = undefined;
  ownSteps = 0;
  runWaiting();
}

function scheduleWaitLimit(): void {
  clearTimeout(waitTimer);
  waitTimer = setTimeout(onWaitTimeout, WAIT_LIMIT);
}

function executeStepBack(steps: number): void {
  ensureListening();
  ownSteps += 1;
  scheduleWaitLimit();
  if (steps === 1) history.back();
  else history.go(-steps);
}

function runWaiting(): void {
  clearTimeout(waitTimer);
  waitTimer = undefined;
  draining = true;
  try {
    while (ownSteps === 0 && waiting.length > 0) {
      const write = waiting.shift();
      write?.();
    }
  } finally {
    draining = false;
  }
  if (waiting.length > 0) {
    waitTimer ??= setTimeout(onWaitTimeout, WAIT_LIMIT);
  }
}

function enqueueStepBack(steps: number, overlayStep = false): void {
  if (steps <= 0) return;
  ensureListening();
  if (ownSteps > 0 || (!draining && waiting.length > 0)) {
    const queued: WaitingStep = () => {
      executeStepBack(steps);
    };
    if (overlayStep) queued[OVERLAY_STEP] = true;
    waiting.push(queued);
    waitTimer ??= setTimeout(onWaitTimeout, WAIT_LIMIT);
    return;
  }
  executeStepBack(steps);
}

/**
 * Steps back `steps` history entries of our own (`history.back()` or `history.go(-steps)`),
 * holding subsequent `afterOwnSteps` writes until the `popstate` arrives.
 * Serialized behind any in-flight step so back-to-back calls never collapse in browsers.
 */
export function stepBack(steps = 1): void {
  enqueueStepBack(steps, false);
}

/**
 * Steps back `steps` entries and runs `write` as soon as that step lands, ahead of any
 * writes queued after this call.
 */
export function stepBackThen(steps: number, write: () => void): void {
  if (steps <= 0) {
    afterOwnSteps(write);
    return;
  }
  ensureListening();
  const run = (): void => {
    executeStepBack(steps);
    waiting.unshift(write);
    waitTimer ??= setTimeout(onWaitTimeout, WAIT_LIMIT);
  };
  if (ownSteps > 0 || (!draining && waiting.length > 0)) {
    waiting.push(run);
    waitTimer ??= setTimeout(onWaitTimeout, WAIT_LIMIT);
    return;
  }
  run();
}

/**
 * Runs `write`, which writes to the history, once no step back of ours is on
 * its way: at once when none is. The router adds and replaces its entries
 * through this, for the reason given at `waiting`.
 */
export function afterOwnSteps(write: () => void): void {
  if (ownSteps === 0 && waiting.length === 0) {
    write();
    return;
  }
  waiting.push(write);
  waitTimer ??= setTimeout(onWaitTimeout, WAIT_LIMIT);
}

function onPopState(): void {
  if (ownSteps > 0) {
    ownSteps -= 1;
    if (ownSteps === 0) runWaiting();
    return;
  }
  const top = opened.pop();
  if (top?.stays?.()) {
    // It stays open (it asks first): its entry goes back on, under what it opens to ask.
    enter(top);
    return;
  }
  top?.close();
}

function pushOpenEntry(close: () => void, stays?: StaysOnBack): Open {
  const mine: Open = { close, stays, entered: false };
  enter(mine);
  return mine;
}

/** Puts `mine` on top of what is open, and its entry in the history once no step of ours is under way. */
function enter(mine: Open): void {
  ensureListening();
  mine.entered = false;
  opened.push(mine);
  afterOwnSteps(() => {
    // Closed, or let go of by the router, before its turn came: there is nothing to add.
    const at = opened.indexOf(mine);
    if (at === -1) return;
    for (const listener of beforePushOverlay) listener();
    const raw: unknown = history.state;
    const base = typeof raw === 'object' && raw !== null ? (raw as Record<string, unknown>) : {};
    history.pushState({ ...base, [MARK]: at + 1 }, '');
    mine.entered = true;
  });
}

function removeOpenEntry(mine: Open): void {
  const at = opened.indexOf(mine);
  // Not in the list: the back button took it out, and the entry with it.
  if (at === -1) return;
  opened.splice(at, 1);
  // Closed before its entry was added: there is none to take back.
  if (!mine.entered) return;
  enqueueStepBack(1, true);
}

/**
 * Registers a back-history entry on `LazyDialog` whenever `isOpen()` is `true`
 * (while the chunk is loading/failed and on every opening of handler-less dialogs),
 * handing that single entry to a child dialog's `closeOnBack` when present without
 * duplicating history entries or firing `history.back()`.
 */
export function provideLazyCloseOnBack(
  isOpen: () => boolean,
  hasLoaded: () => boolean,
  close: () => void,
): void {
  let held: Open | undefined;
  let claimable = false;
  let claimedByChild = false;
  let wasOpen = false;
  let claimEpoch = 0;

  $effect.pre(() => {
    const openNow = isOpen();
    const loadedNow = hasLoaded();
    if (!openNow) {
      wasOpen = false;
      claimable = false;
      claimedByChild = false;
      claimEpoch += 1;
      if (held) {
        const mine = held;
        held = undefined;
        removeOpenEntry(mine);
      }
      return;
    }
    wasOpen = true;
    if (!loadedNow) {
      claimable = false;
      held ??= pushOpenEntry(close);
      return;
    }
    if (!claimedByChild) {
      held ??= pushOpenEntry(close);
      claimable = true;
      const epoch = ++claimEpoch;
      queueMicrotask(() => {
        if (epoch !== claimEpoch) return;
        claimable = false;
        if (!claimedByChild && wasOpen && held && !opened.includes(held)) {
          held = pushOpenEntry(close);
        }
      });
    }
  });

  $effect.pre(() => () => {
    claimEpoch += 1;
    claimable = false;
    claimedByChild = false;
    if (held) {
      const mine = held;
      held = undefined;
      removeOpenEntry(mine);
    }
  });

  setLazyBack({
    claim: (childClose, childStays) => {
      if (!claimable || !held) return undefined;
      if (!opened.includes(held)) {
        held = undefined;
        claimable = false;
        claimedByChild = true;
        return undefined;
      }
      const mine = held;
      held = undefined;
      claimable = false;
      claimedByChild = true;
      mine.close = childClose;
      mine.stays = childStays;
      return mine;
    },
  });
}

function currentLazyBack(): LazyBackSlot | undefined {
  try {
    return hasLazyBack() ? getLazyBack() : undefined;
  } catch {
    // Called inside a headless `$effect.root` outside any component initialization.
    return undefined;
  }
}

/**
 * Call while a component is being set up. While `stays` says so as "back"
 * comes, it is not closed: it keeps its entry and does what `stays` does.
 */
export function closeOnBack(isOpen: () => boolean, close: () => void, stays?: StaysOnBack): void {
  const lazy = currentLazyBack();
  // `pre`: such effects run from the outside in. When a card and a sheet over
  // it are both open from the start, the card is entered first and the sheet
  // is what "back" closes first.
  $effect.pre(() => {
    if (!isOpen()) return;
    const mine = lazy?.claim(close, stays) ?? pushOpenEntry(close, stays);
    return () => {
      removeOpenEntry(mine);
    };
  });
}

/** Whether something that the back button closes is open: a drawer, a sheet, a dialog. */
export function overlayOpen(): boolean {
  return opened.length > 0;
}

/**
 * Lets go of the entries of everything that is open, and says how many there
 * were. The router calls this when it goes somewhere else while a drawer or
 * a sheet is open (a board was chosen in the drawer): it then puts the new
 * address in place of the overlay's entry, and the overlay, when it closes a
 * moment later, leaves the history alone.
 */
export function releaseOverlayEntries(): number {
  // Only what has an entry counts: something still waiting for its turn gets none.
  const entered = opened.filter((one) => one.entered).length;
  opened.length = 0;
  // Cancel overlay-removal steps still queued in `waiting` so the caller accounts for them once.
  let cancelled = 0;
  for (let i = waiting.length - 1; i >= 0; i -= 1) {
    if (waiting[i]?.[OVERLAY_STEP]) {
      waiting.splice(i, 1);
      cancelled += 1;
    }
  }
  if (ownSteps === 0 && waiting.length === 0) {
    clearTimeout(waitTimer);
    waitTimer = undefined;
  }
  return entered + cancelled;
}
