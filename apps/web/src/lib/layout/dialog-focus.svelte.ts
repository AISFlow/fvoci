/**
 * Reactive dialog focus-return wiring shared by `LazyDialog`, `Dialog`, and
 * `ConfirmDialog`.
 *
 * Captures the opener synchronously in `$effect.pre` when `open` flips to `true`
 * (including before a `LazyDialog` chunk finishes importing) and exposes a
 * typed Svelte context handle (`createContext`) so `Dialog.Content` restores
 * focus to the trigger, `"…"` menu button, or nearest live ancestor / `<main>`.
 */
import { createContext } from 'svelte';

import {
  bindDialogSurfaceOpener,
  claimDialogOpener,
  initDialogPointerTracking,
  restoreDialogFocus,
  type CapturedDialogOpener,
} from '$lib/focus.ts';

export interface DialogFocusHandle {
  bindSurface: (surface: HTMLElement | null) => void;
  restore: (event: Event, closingSurface?: HTMLElement | null) => void;
}

interface LazyOpenerSlot {
  claim: () => CapturedDialogOpener | undefined;
  isRouted: () => boolean;
}

const routedDialogSurfaces = new WeakSet<Element>();
const [getLazySlot, setLazySlot, hasLazySlot] = createContext<LazyOpenerSlot>();
const [getDialogFocus, setDialogFocus, hasDialogFocus] = createContext<DialogFocusHandle>();

/** Returns whether `modal` is the bound surface of a URL-routed `LazyDialog` (`backEntry === false`). */
export function isRoutedDialogSurface(modal: Element): boolean {
  return routedDialogSurfaces.has(modal);
}

/**
 * Captures the opener on `LazyDialog` as soon as `open` becomes `true`, before
 * its lazy dialog module finishes loading, and hands it once to the child `Dialog`.
 */
export function provideLazyDialogOpener(
  isOpen: () => boolean,
  isRouted: () => boolean = () => false,
): void {
  initDialogPointerTracking();
  let held: CapturedDialogOpener | undefined;
  let wasOpen = false;

  $effect.pre(() => {
    const now = isOpen();
    if (now && !wasOpen) {
      held = claimDialogOpener();
    } else if (!now) {
      held = undefined;
    }
    wasOpen = now;
  });

  setLazySlot({
    claim: () => {
      const taken = held;
      held = undefined;
      return taken;
    },
    isRouted,
  });
}

/**
 * Tracks the opener for a `Dialog.Root` or `AlertDialog.Root` bound by `open`,
 * claiming any pre-captured opener from an enclosing `LazyDialog` first.
 */
export function provideDialogFocus(isOpen: () => boolean): DialogFocusHandle {
  initDialogPointerTracking();
  const lazy = hasLazySlot() ? getLazySlot() : undefined;
  // Shadow immediately so nested dialogs inside a routed `CardDialog` never inherit `isRouted() === true`.
  setLazySlot({ claim: () => undefined, isRouted: () => false });
  let opener: CapturedDialogOpener | undefined;
  let surfaceRef: HTMLElement | null = null;
  let wasOpen = false;

  $effect.pre(() => {
    const now = isOpen();
    if (now && !wasOpen) {
      opener = lazy?.claim() ?? claimDialogOpener();
      bindDialogSurfaceOpener(surfaceRef, opener);
    }
    wasOpen = now;
  });

  const handle: DialogFocusHandle = {
    bindSurface: (surface) => {
      if (surface) {
        if (surfaceRef && surfaceRef !== surface) routedDialogSurfaces.delete(surfaceRef);
        surfaceRef = surface;
        if (lazy?.isRouted()) routedDialogSurfaces.add(surface);
        else routedDialogSurfaces.delete(surface);
        bindDialogSurfaceOpener(surface, opener);
        return;
      }
      if (surfaceRef) routedDialogSurfaces.delete(surfaceRef);
      queueMicrotask(() => {
        if (!wasOpen) {
          opener = undefined;
          surfaceRef = null;
        }
      });
    },
    restore: (event, closingSurface) => {
      const target = closingSurface ?? surfaceRef;
      if (target) routedDialogSurfaces.delete(target);
      if (surfaceRef) routedDialogSurfaces.delete(surfaceRef);
      restoreDialogFocus(event, opener, target);
      opener = undefined;
      surfaceRef = null;
    },
  };
  return setDialogFocus(handle);
}

/** Reads the enclosing `Dialog.Root`'s focus-return handle, if present. */
export function useDialogFocus(): DialogFocusHandle | undefined {
  return hasDialogFocus() ? getDialogFocus() : undefined;
}
