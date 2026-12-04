/** Where the focus is, when the answer is "nowhere", and moving it onto what was just revealed. */

const FOCUSABLE_CONTROL =
  'button, a[href], input, select, textarea, summary, [contenteditable="true"], [tabindex]:not([tabindex="-1"])';
const DIALOG_SURFACE =
  '[data-slot="dialog-content"], [data-slot="alert-dialog-content"], [data-slot="sheet-content"]';
const CLOSING_DIALOG_SURFACE =
  '[data-slot="dialog-content"][data-state="closed"], [data-slot="alert-dialog-content"][data-state="closed"], [data-slot="sheet-content"][data-state="closed"]';
const MENU_SURFACE = '[role="menu"], [data-slot="dropdown-menu-content"]';

/**
 * Snapshot of the trigger element and its ancestor chain captured at the moment
 * an `open`-bound dialog opens, so focus can return even if the trigger unmounts.
 */
export interface CapturedDialogOpener {
  readonly trigger: HTMLElement | null;
  readonly ancestors: readonly HTMLElement[];
  readonly parentDialog: HTMLElement | null;
}

const surfaceOpeners = new WeakMap<HTMLElement, CapturedDialogOpener>();
let pendingOpener: CapturedDialogOpener | undefined;
let lastPressed: { element: HTMLElement; at: number } | undefined;
let trackingPointers = false;

export function initDialogPointerTracking(): void {
  if (trackingPointers || typeof document === 'undefined') return;
  trackingPointers = true;
  document.addEventListener(
    'pointerdown',
    (event) => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const control = target.closest<HTMLElement>(FOCUSABLE_CONTROL);
      if (control) lastPressed = { element: control, at: performance.now() };
    },
    { capture: true, passive: true },
  );
}

initDialogPointerTracking();

/**
 * Whether the focus is on nothing: on the page itself, or on a box around `home` that only
 * holds it. Safari does not focus a link or a button that a mouse presses, and leaves the
 * focus on the nearest box around it that can hold one; when what was pressed then goes away,
 * the focus is no more anywhere than it is on the page in the other engines. `home` is where
 * the focus would be sent.
 */
export function focusAdrift(home: Element | null | undefined): boolean {
  return adrift(document.activeElement, home);
}

function adrift(active: Element | null, home: Element | null | undefined): boolean {
  if (!active || active === document.body) return true;
  if (!home || active === home || !(active instanceof HTMLElement)) return false;
  return active.tabIndex < 0 && active.contains(home);
}

/**
 * Where the focus goes back to once a form that was sent and refused is open again: `from`,
 * what had it as the form was sent (a browser takes it from a control that is off meanwhile),
 * or `home` where `from` was adrift or is gone. None where the focus has gone on elsewhere
 * since: whoever went on is not pulled back.
 */
export function focusBack(from: Element | null, home: HTMLElement | null): HTMLElement | null {
  if (document.activeElement !== from && !focusAdrift(home)) return null;
  return from instanceof HTMLElement && from.isConnected && !adrift(from, home) ? from : home;
}

/**
 * Moves the focus to an element that was just unhidden (`visibility: hidden`) or freed from
 * `inert`. WebKit skips style recalculation inside `focus()` while any `<link rel="stylesheet">`
 * (such as a lazy font sheet) is pending, so `isFocusable()` still sees the stale hidden or
 * inert style and drops focus to `document.body`. Calling `getBoundingClientRect()` forces
 * style and layout to catch up regardless of pending sheets.
 */
export function focusRevealed(
  element: HTMLElement | null | undefined,
  options?: FocusOptions,
): void {
  if (!element?.isConnected) return;
  element.getBoundingClientRect();
  element.focus(options);
}

/**
 * What opened a sheet, a dialog or a drawer, for the focus to go back to once it closes. Safari
 * does not focus a link or a button that a mouse or a finger presses, so what has the focus
 * when it opens may be the page itself: what was pressed is taken from the event instead.
 */
export class Opener {
  #element: HTMLElement | null = null;

  /** Remembers what `event` was on, else what has the focus now (the page itself is nothing). */
  remember(event?: Event): void {
    const target = event?.currentTarget;
    this.#element = target instanceof HTMLElement ? target : focusedElement();
  }

  /** Remembers `element`, in place of what an event would say. */
  hold(element: HTMLElement | null | undefined): void {
    this.#element = element ?? null;
  }

  /** Reads the remembered element without forgetting it, if still connected. */
  peek(): HTMLElement | null {
    return this.#element?.isConnected ? this.#element : null;
  }

  /** What opened, while it is still on the page; forgotten once taken. */
  take(): HTMLElement | null {
    const element = this.#element;
    this.#element = null;
    return element?.isConnected ? element : null;
  }
}

/** The element that has the focus; none where that is the page itself. */
function focusedElement(): HTMLElement | null {
  const active = document.activeElement;
  return active instanceof HTMLElement &&
    active !== document.body &&
    active !== document.documentElement
    ? active
    : null;
}

/** Snapshots `trigger` together with its live ancestor chain before anything unmounts. */
export function snapshotDialogOpener(
  trigger: HTMLElement | null | undefined,
): CapturedDialogOpener {
  const element = trigger ?? null;
  const ancestors: HTMLElement[] = [];
  let parentDialog: HTMLElement | null = null;
  for (
    let cur = element?.parentElement ?? null;
    cur && cur !== document.body && cur !== document.documentElement;
    cur = cur.parentElement
  ) {
    if (!parentDialog && cur.matches(DIALOG_SURFACE)) parentDialog = cur;
    ancestors.push(cur);
  }
  return { trigger: element, ancestors, parentDialog };
}

/**
 * Runs `fn` with `trigger` (e.g. an `ActionMenu`'s `"…"` button) recorded as the
 * opener for any dialog whose `open` state flips to `true` during `fn`.
 */
export function withDialogOpener<T>(trigger: HTMLElement | null | undefined, fn: () => T): T {
  initDialogPointerTracking();
  if (trigger) pendingOpener = snapshotDialogOpener(trigger);
  try {
    return fn();
  } finally {
    const scheduled = pendingOpener;
    queueMicrotask(() => {
      if (pendingOpener === scheduled) pendingOpener = undefined;
    });
  }
}

function candidateOpenerElement(): HTMLElement | null {
  initDialogPointerTracking();
  const active = focusedElement();
  if (active) {
    if (active.closest(MENU_SURFACE)) {
      const menuTrigger = document.querySelector<HTMLElement>(
        '[aria-haspopup="menu"][aria-expanded="true"], [aria-haspopup="dialog"][aria-expanded="true"]',
      );
      if (menuTrigger) return menuTrigger;
    }
    return active;
  }
  if (lastPressed && performance.now() - lastPressed.at < 1000 && lastPressed.element.isConnected) {
    return lastPressed.element;
  }
  return null;
}

/** Claims the pending menu opener if present, otherwise snapshots the current opener. */
export function claimDialogOpener(): CapturedDialogOpener {
  if (pendingOpener) {
    const claimed = pendingOpener;
    pendingOpener = undefined;
    return claimed;
  }
  return snapshotDialogOpener(candidateOpenerElement());
}

/** Associates a mounted dialog surface with its captured opener so chained dialogs can follow it. */
export function bindDialogSurfaceOpener(
  surface: HTMLElement | null | undefined,
  opener: CapturedDialogOpener | undefined,
): void {
  if (surface && opener) surfaceOpeners.set(surface, opener);
}

function isVisibleConnected(element: HTMLElement): boolean {
  if (!element.isConnected) return false;
  if (element.closest(CLOSING_DIALOG_SURFACE)) return false;
  if (element.closest('[inert], [hidden], [aria-hidden="true"]')) return false;
  for (
    let cur: HTMLElement | null = element;
    cur && cur !== document.documentElement;
    cur = cur.parentElement
  ) {
    const style = window.getComputedStyle(cur);
    if (style.display === 'none' || style.visibility === 'hidden') return false;
  }
  return true;
}

function isDisabledControl(element: HTMLElement): boolean {
  if (element.getAttribute('aria-disabled') === 'true') return true;
  return (
    (element instanceof HTMLButtonElement ||
      element instanceof HTMLInputElement ||
      element instanceof HTMLSelectElement ||
      element instanceof HTMLTextAreaElement) &&
    element.disabled
  );
}

function isFocusableTarget(element: HTMLElement): boolean {
  return element.hasAttribute('tabindex') || element.matches(FOCUSABLE_CONTROL);
}

function closingParentDialogOf(opener: CapturedDialogOpener | undefined): HTMLElement | null {
  const parent = opener?.parentDialog;
  if (
    parent &&
    (!parent.isConnected ||
      parent.getAttribute('data-state') === 'closed' ||
      parent.closest(CLOSING_DIALOG_SURFACE) !== null)
  ) {
    return parent;
  }
  return opener?.trigger?.closest<HTMLElement>(CLOSING_DIALOG_SURFACE) ?? null;
}

/** Resolves the best connected element to receive focus when a dialog closes. */
export function resolveDialogRestoreTarget(
  opener: CapturedDialogOpener | undefined,
  visited = new Set<HTMLElement>(),
): HTMLElement | null {
  const closingParent = closingParentDialogOf(opener);
  if (
    !closingParent &&
    opener?.trigger &&
    isVisibleConnected(opener.trigger) &&
    !isDisabledControl(opener.trigger) &&
    isFocusableTarget(opener.trigger)
  ) {
    return opener.trigger;
  }
  if (closingParent && !visited.has(closingParent)) {
    visited.add(closingParent);
    const chained = surfaceOpeners.get(closingParent);
    if (chained) return resolveDialogRestoreTarget(chained, visited);
  }
  for (const ancestor of opener?.ancestors ?? []) {
    if (
      isVisibleConnected(ancestor) &&
      !isDisabledControl(ancestor) &&
      isFocusableTarget(ancestor)
    ) {
      return ancestor;
    }
  }
  if (typeof document !== 'undefined') {
    const main = document.querySelector<HTMLElement>('main, [role="main"]');
    if (main && isVisibleConnected(main)) {
      if (!main.hasAttribute('tabindex')) main.setAttribute('tabindex', '-1');
      return main;
    }
  }
  for (const ancestor of opener?.ancestors ?? []) {
    if (isVisibleConnected(ancestor)) {
      if (!ancestor.hasAttribute('tabindex')) ancestor.setAttribute('tabindex', '-1');
      return ancestor;
    }
  }
  return null;
}

/**
 * Restores focus when a dialog closes, unless `event` was already handled or
 * focus has already moved to another live element outside closing dialogs.
 */
export function restoreDialogFocus(
  event: Event,
  opener: CapturedDialogOpener | undefined,
  closingSurface?: HTMLElement | null,
): void {
  if (event.defaultPrevented) return;
  const active = focusedElement();
  if (
    active &&
    !closingSurface?.contains(active) &&
    isVisibleConnected(active) &&
    !isDisabledControl(active)
  ) {
    event.preventDefault();
    return;
  }
  const target = resolveDialogRestoreTarget(opener);
  if (!target) return;
  event.preventDefault();
  focusRevealed(target, { preventScroll: true });
}
