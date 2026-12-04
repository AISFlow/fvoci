/**
 * Lifecycle tests for `LazyDialog`: pending open, open-then-close race before
 * arrival, failure fallback + busy Retry focus stability + duplicate-click
 * guard, `staleBuild.detected` reload action (including focus retention across
 * Retry -> Reload and clicking both `LazyDialog` and `LazyView` Reload buttons),
 * and `closeOnBack` history cleanup.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import * as chunkReload from '$lib/chunk-reload.svelte.ts';
import { isOverlayEntry } from '$lib/layout/back.svelte.ts';

import { makeDialogControl } from './dialog-control.svelte.ts';
import LazyDialogHarness from './LazyDialogHarness.svelte';
import LazySampleDialog from './LazySampleDialog.svelte';
import type LazySampleView from './LazySampleView.svelte';
import LazyViewHarness from './LazyViewHarness.svelte';

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve: (value: T) => void = () => undefined;
  let reject: (reason?: unknown) => void = () => undefined;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 25));

beforeEach(() => {
  chunkReload.staleBuild.resetForTests();
  history.replaceState(null, '', '/w/t/boards/b/v');
});

afterEach(async () => {
  cleanup();
  chunkReload.staleBuild.resetForTests();
  vi.restoreAllMocks();
  await settle();
});

describe('LazyDialog', () => {
  it('fetches on first open and renders the dialog when the module arrives', async () => {
    const gate = deferred<{ default: typeof LazySampleDialog }>();
    const load = vi.fn(() => gate.promise);
    const chunk = new chunkReload.LazyChunk(load);
    const control = makeDialogControl(false);

    render(LazyDialogHarness, { props: { chunk, control } });
    expect(load).not.toHaveBeenCalled();

    control.open = true;
    flushSync();
    expect(load).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId('loaded-dialog')).toBeNull();

    gate.resolve({ default: LazySampleDialog });
    expect(await screen.findByTestId('loaded-dialog')).toBeInTheDocument();
    expect(load).toHaveBeenCalledTimes(1);
  });

  it('does not flash open if closed before the module arrives, and reopens from cache', async () => {
    const gate = deferred<{ default: typeof LazySampleDialog }>();
    const load = vi.fn(() => gate.promise);
    const chunk = new chunkReload.LazyChunk(load);
    const control = makeDialogControl(true);

    render(LazyDialogHarness, { props: { chunk, control } });
    expect(load).toHaveBeenCalledTimes(1);

    control.open = false;
    flushSync();

    gate.resolve({ default: LazySampleDialog });
    await settle();
    expect(screen.queryByTestId('loaded-dialog')).toBeNull();

    control.open = true;
    flushSync();
    expect(await screen.findByTestId('loaded-dialog')).toBeInTheDocument();
    expect(load).toHaveBeenCalledTimes(1);
  });

  it('shows a single Close button on failure, stays mounted with busy Retry, and recovers', async () => {
    let attempt = deferred<{ default: typeof LazySampleDialog }>();
    const load = vi.fn(() => attempt.promise);
    const chunk = new chunkReload.LazyChunk(load);
    const control = makeDialogControl(true);

    render(LazyDialogHarness, { props: { chunk, control } });
    attempt.reject(new Error('network down'));

    const fallback = await screen.findByTestId('lazy-dialog-fallback');
    expect(fallback).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: 'Close' })).toHaveLength(1);

    const retry = screen.getByRole('button', { name: 'Try again' });
    retry.focus();
    expect(document.activeElement).toBe(retry);

    // Retry fails once while keeping the fallback mounted, ignoring duplicate clicks, and keeping focus.
    attempt = deferred<{ default: typeof LazySampleDialog }>();
    await fireEvent.click(retry);
    await fireEvent.click(retry);
    expect(load).toHaveBeenCalledTimes(2);
    expect(screen.getByTestId('lazy-dialog-fallback')).toBe(fallback);
    expect(retry).toHaveAttribute('aria-busy', 'true');
    expect(document.activeElement).toBe(retry);

    attempt.reject(new Error('still offline'));
    await waitFor(() => {
      expect(retry).not.toHaveAttribute('aria-busy');
    });
    expect(screen.getByTestId('lazy-dialog-fallback')).toBe(fallback);
    expect(document.activeElement).toBe(retry);

    // Next retry succeeds and mounts the real dialog.
    attempt = deferred<{ default: typeof LazySampleDialog }>();
    await fireEvent.click(retry);
    attempt.resolve({ default: LazySampleDialog });
    expect(await screen.findByTestId('loaded-dialog')).toBeInTheDocument();
    expect(load).toHaveBeenCalledTimes(3);
  });

  it('keeps focus across Retry -> Reload and triggers reload from both LazyDialog and LazyView', async () => {
    const reloadCalls: number[] = [];
    const register = chunkReload.registerActiveBodySettler(async () => {
      await Promise.resolve();
      reloadCalls.push(1);
    });
    const originalLocation = window.location;
    const reloadSpy = vi.fn();
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { origin: originalLocation.origin, reload: reloadSpy },
    });

    try {
      const dialogChunk = new chunkReload.LazyChunk<typeof LazySampleDialog>(() =>
        Promise.reject(new Error('404')),
      );
      const viewChunk = new chunkReload.LazyChunk<typeof LazySampleView>(() =>
        Promise.reject(new Error('404')),
      );
      const control = makeDialogControl(true);

      render(LazyDialogHarness, { props: { chunk: dialogChunk, control } });
      render(LazyViewHarness, { props: { chunk: viewChunk, fullPage: true } });

      const fallback = await screen.findByTestId('lazy-dialog-fallback');
      const dialogActionBtn = within(fallback).getByRole('button', { name: 'Try again' });
      dialogActionBtn.focus();
      expect(document.activeElement).toBe(dialogActionBtn);

      chunkReload.staleBuild.detected = true;
      flushSync();

      // Same button DOM element stays focused as its label switches from Try again to Reload.
      expect(document.activeElement).toBe(dialogActionBtn);
      const dialogReload = within(fallback).getByRole('button', { name: 'Reload' });
      expect(dialogReload).toBe(dialogActionBtn);

      await fireEvent.click(dialogReload);
      await waitFor(() => {
        expect(reloadCalls).toHaveLength(1);
        expect(reloadSpy).toHaveBeenCalledTimes(1);
      });

      // Close the modal dialog so LazyView behind it is interactive, then click LazyView's Reload button too.
      control.open = false;
      flushSync();
      const viewReload = await screen.findByRole('button', { name: 'Reload' });
      expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull();
      await fireEvent.click(viewReload);
      await waitFor(() => {
        expect(reloadCalls).toHaveLength(2);
        expect(reloadSpy).toHaveBeenCalledTimes(2);
      });
    } finally {
      register();
      Object.defineProperty(window, 'location', { configurable: true, value: originalLocation });
    }
  });

  it('adds and cleans up one overlay history entry on failure unless backEntry is false', async () => {
    expect(isOverlayEntry(history.state)).toBe(false);
    const pushSpy = vi.spyOn(history, 'pushState');
    const chunk = new chunkReload.LazyChunk<typeof LazySampleDialog>(() =>
      Promise.reject(new Error('offline')),
    );
    const control = makeDialogControl(true);

    const view = render(LazyDialogHarness, { props: { chunk, control } });
    await screen.findByTestId('lazy-dialog-fallback');
    expect(pushSpy).toHaveBeenCalledTimes(1);
    expect(isOverlayEntry(history.state)).toBe(true);

    // Closing via the button pops the overlay history entry cleanly.
    await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    await waitFor(() => {
      expect(control.open).toBe(false);
      expect(isOverlayEntry(history.state)).toBe(false);
    });
    view.unmount();
    await settle();

    // Reopening and pressing browser Back closes the fallback dialog.
    const secondChunk = new chunkReload.LazyChunk<typeof LazySampleDialog>(() =>
      Promise.reject(new Error('offline')),
    );
    const control2 = makeDialogControl(true);
    const view2 = render(LazyDialogHarness, { props: { chunk: secondChunk, control: control2 } });
    await screen.findByTestId('lazy-dialog-fallback');
    expect(isOverlayEntry(history.state)).toBe(true);
    history.back();
    await waitFor(() => {
      expect(control2.open).toBe(false);
      expect(isOverlayEntry(history.state)).toBe(false);
    });
    view2.unmount();
    await settle();

    // URL-addressed dialogs (`backEntry={false}`) push no synthetic overlay entry.
    pushSpy.mockClear();
    const cardChunk = new chunkReload.LazyChunk<typeof LazySampleDialog>(() =>
      Promise.reject(new Error('offline')),
    );
    const cardControl = makeDialogControl(true);
    render(LazyDialogHarness, {
      props: { chunk: cardChunk, control: cardControl, backEntry: false },
    });
    await screen.findByTestId('lazy-dialog-fallback');
    expect(pushSpy).not.toHaveBeenCalled();
    expect(isOverlayEntry(history.state)).toBe(false);
  });

  it('cancels a pending LazyDialog immediately on Escape before its chunk resolves and ignores IME composition', async () => {
    const gate = deferred<{ default: typeof LazySampleDialog }>();
    const load = vi.fn(() => gate.promise);
    const chunk = new chunkReload.LazyChunk(load);
    const control = makeDialogControl(true);

    const outerEscape = vi.fn();
    document.addEventListener('keydown', outerEscape);
    try {
      render(LazyDialogHarness, { props: { chunk, control } });
      expect(load).toHaveBeenCalledTimes(1);
      await waitFor(() => {
        expect(isOverlayEntry(history.state)).toBe(true);
      });

      // Composing Escape (IME) must not cancel the pending dialog.
      await fireEvent.keyDown(document.body, { key: 'Escape', isComposing: true });
      expect(control.open).toBe(true);

      // Plain Escape cancels immediately and stops propagation so an underlying dialog stays open.
      outerEscape.mockClear();
      await fireEvent.keyDown(document.body, { key: 'Escape' });
      expect(control.open).toBe(false);
      expect(outerEscape).not.toHaveBeenCalled();
      await waitFor(() => {
        expect(isOverlayEntry(history.state)).toBe(false);
      });

      // Late arrival of the chunk must not flash the dialog open.
      gate.resolve({ default: LazySampleDialog });
      await settle();
      expect(screen.queryByTestId('loaded-dialog')).toBeNull();
    } finally {
      document.removeEventListener('keydown', outerEscape);
    }
  });

  it('does not cancel a pending backEntry=false dialog underneath an open loaded overlay dialog', async () => {
    const routedGate = deferred<{ default: typeof LazySampleDialog }>();
    const routedChunk = new chunkReload.LazyChunk(() => routedGate.promise);
    const routedControl = makeDialogControl(true);

    const overlayChunk = new chunkReload.LazyChunk(() =>
      Promise.resolve({ default: LazySampleDialog }),
    );
    const overlayControl = makeDialogControl(true);

    render(LazyDialogHarness, {
      props: { chunk: routedChunk, control: routedControl, backEntry: false, label: 'Routed' },
    });
    render(LazyDialogHarness, {
      props: { chunk: overlayChunk, control: overlayControl, backEntry: true, label: 'Overlay' },
    });

    expect(await screen.findByTestId('loaded-dialog')).toBeInTheDocument();
    await waitFor(() => {
      expect(isOverlayEntry(history.state)).toBe(true);
    });

    // Escape must reach the loaded overlay dialog and NOT cancel the pending routed dialog underneath.
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(routedControl.open).toBe(true);
    await waitFor(() => {
      expect(overlayControl.open).toBe(false);
      expect(screen.queryByTestId('loaded-dialog')).toBeNull();
      expect(isOverlayEntry(history.state)).toBe(false);
    });

    // Once the loaded overlay has closed, a second Escape cancels the underlying pending dialog.
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(routedControl.open).toBe(false);
  });

  it('cancels stacked pending LazyDialogs in LIFO order (top backEntry=true first, underlying backEntry=false second)', async () => {
    const bottomGate = deferred<{ default: typeof LazySampleDialog }>();
    const bottomChunk = new chunkReload.LazyChunk(() => bottomGate.promise);
    const bottomControl = makeDialogControl(true);

    const topGate = deferred<{ default: typeof LazySampleDialog }>();
    const topChunk = new chunkReload.LazyChunk(() => topGate.promise);
    const topControl = makeDialogControl(true);

    render(LazyDialogHarness, {
      props: { chunk: bottomChunk, control: bottomControl, backEntry: false, label: 'Bottom' },
    });
    render(LazyDialogHarness, {
      props: { chunk: topChunk, control: topControl, backEntry: true, label: 'Top' },
    });

    await waitFor(() => {
      expect(isOverlayEntry(history.state)).toBe(true);
    });

    // First Escape cancels ONLY the topmost pending dialog (`backEntry={true}`).
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(topControl.open).toBe(false);
    expect(bottomControl.open).toBe(true);
    await waitFor(() => {
      expect(isOverlayEntry(history.state)).toBe(false);
    });

    // Second Escape cancels the underlying pending dialog (`backEntry={false}`).
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(bottomControl.open).toBe(false);

    // Late arrival of both chunks must not flash either dialog open.
    topGate.resolve({ default: LazySampleDialog });
    bottomGate.resolve({ default: LazySampleDialog });
    await settle();
    expect(screen.queryByTestId('loaded-dialog')).toBeNull();
  });

  it('cancels a newly opened pending backEntry=true dialog over an already-open loaded backEntry=false dialog without closing the underlying dialog', async () => {
    const cardChunk = new chunkReload.LazyChunk(() =>
      Promise.resolve({ default: LazySampleDialog }),
    );
    const cardControl = makeDialogControl(true);

    const overlayGate = deferred<{ default: typeof LazySampleDialog }>();
    const overlayChunk = new chunkReload.LazyChunk(() => overlayGate.promise);
    const overlayControl = makeDialogControl(false);

    render(LazyDialogHarness, {
      props: { chunk: cardChunk, control: cardControl, backEntry: false, label: 'Card' },
    });
    expect(await screen.findByTestId('loaded-dialog')).toBeInTheDocument();
    expect(isOverlayEntry(history.state)).toBe(false);

    render(LazyDialogHarness, {
      props: { chunk: overlayChunk, control: overlayControl, backEntry: true, label: 'Overlay' },
    });
    overlayControl.open = true;
    flushSync();
    await waitFor(() => {
      expect(isOverlayEntry(history.state)).toBe(true);
    });

    // First Escape cancels ONLY the pending overlay dialog and leaves the underlying card dialog open.
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(overlayControl.open).toBe(false);
    expect(cardControl.open).toBe(true);
    expect(screen.getByTestId('loaded-dialog')).toBeInTheDocument();
    await waitFor(() => {
      expect(isOverlayEntry(history.state)).toBe(false);
    });

    // Late arrival of the overlay chunk must not flash a second dialog open.
    overlayGate.resolve({ default: LazySampleDialog });
    await settle();
    expect(screen.getAllByTestId('loaded-dialog')).toHaveLength(1);

    // Second Escape now reaches the underlying card dialog and closes it.
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    await waitFor(() => {
      expect(cardControl.open).toBe(false);
      expect(screen.queryByTestId('loaded-dialog')).toBeNull();
    });
  });

  it('cancels a pending backEntry=true dialog mounted before a pending backEntry=false dialog without deadlocking', async () => {
    const overlayGate = deferred<{ default: typeof LazySampleDialog }>();
    const overlayChunk = new chunkReload.LazyChunk(() => overlayGate.promise);
    const overlayControl = makeDialogControl(true);

    const routedGate = deferred<{ default: typeof LazySampleDialog }>();
    const routedChunk = new chunkReload.LazyChunk(() => routedGate.promise);
    const routedControl = makeDialogControl(true);

    // Mount `backEntry={true}` BEFORE `backEntry={false}` so `backEntry={false}` sits at the end of `pendingStack`.
    render(LazyDialogHarness, {
      props: { chunk: overlayChunk, control: overlayControl, backEntry: true, label: 'Overlay' },
    });
    render(LazyDialogHarness, {
      props: { chunk: routedChunk, control: routedControl, backEntry: false, label: 'Routed' },
    });

    await waitFor(() => {
      expect(isOverlayEntry(history.state)).toBe(true);
    });

    // First Escape cancels ONLY the pending `backEntry={true}` overlay dialog.
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(overlayControl.open).toBe(false);
    expect(routedControl.open).toBe(true);
    await waitFor(() => {
      expect(isOverlayEntry(history.state)).toBe(false);
    });

    // Second Escape cancels the pending `backEntry={false}` routed dialog.
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(routedControl.open).toBe(false);

    // Late arrival of both chunks must not flash either dialog open.
    overlayGate.resolve({ default: LazySampleDialog });
    routedGate.resolve({ default: LazySampleDialog });
    await settle();
    expect(screen.queryByTestId('loaded-dialog')).toBeNull();
  });

  it('distinguishes underlying routed [data-card-dialog] from nested modals opened above [data-card-dialog]', async () => {
    const routedGate = deferred<{ default: typeof LazySampleDialog }>();
    const routedChunk = new chunkReload.LazyChunk(() => routedGate.promise);
    const routedControl = makeDialogControl(true);

    const pendingOverlayGate = deferred<{ default: typeof LazySampleDialog }>();
    const pendingOverlayChunk = new chunkReload.LazyChunk(() => pendingOverlayGate.promise);
    const pendingOverlayControl = makeDialogControl(true);

    const nestedCardChunk = new chunkReload.LazyChunk(() =>
      Promise.resolve({ default: LazySampleDialog }),
    );
    const nestedCardControl = makeDialogControl(false);

    // 1. `pendingOverlay` (`backEntry=true`) opens BEFORE routed `[data-card-dialog]` (`backEntry=false`) resolves.
    render(LazyDialogHarness, {
      props: {
        chunk: pendingOverlayChunk,
        control: pendingOverlayControl,
        backEntry: true,
        label: 'PendingOverlay',
      },
    });
    render(LazyDialogHarness, {
      props: {
        chunk: routedChunk,
        control: routedControl,
        backEntry: false,
        label: 'RoutedCard',
        cardDialog: true,
      },
    });
    routedGate.resolve({ default: LazySampleDialog });
    expect(await screen.findByText('RoutedCard')).toBeInTheDocument();

    // Now open a nested `[data-card-dialog]` (`backEntry=true`) ON TOP OF the routed `[data-card-dialog]`.
    render(LazyDialogHarness, {
      props: {
        chunk: nestedCardChunk,
        control: nestedCardControl,
        backEntry: true,
        label: 'NestedCardModal',
        cardDialog: true,
      },
    });
    nestedCardControl.open = true;
    flushSync();
    expect(await screen.findByText('NestedCardModal')).toBeInTheDocument();
    expect(document.querySelectorAll('[data-card-dialog]')).toHaveLength(2);

    // First Escape must NOT cancel `pendingOverlay`: `hasNewerOpenModal` detects `NestedCardModal` above `RoutedCard`.
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(pendingOverlayControl.open).toBe(true);
    expect(routedControl.open).toBe(true);
    await waitFor(() => {
      expect(nestedCardControl.open).toBe(false);
      expect(document.querySelectorAll('[data-card-dialog]')).toHaveLength(1);
    });

    // Second Escape: only the underlying routed `[data-card-dialog]` remains, so `pendingOverlay` cancels cleanly!
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(pendingOverlayControl.open).toBe(false);
    expect(routedControl.open).toBe(true);
    expect(screen.getByText('RoutedCard')).toBeInTheDocument();

    // Third Escape closes the underlying routed `[data-card-dialog]`.
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    await waitFor(() => {
      expect(routedControl.open).toBe(false);
    });
  });

  it('closes a newly opened embedded [data-card-dialog] (backEntry=true) before a pending overlay even after a prior overlay closes', async () => {
    const overlayAChunk = new chunkReload.LazyChunk(() =>
      Promise.resolve({ default: LazySampleDialog }),
    );
    const overlayAControl = makeDialogControl(true);

    const pendingBGate = deferred<{ default: typeof LazySampleDialog }>();
    const pendingBChunk = new chunkReload.LazyChunk(() => pendingBGate.promise);
    const pendingBControl = makeDialogControl(false);

    const embeddedCardCChunk = new chunkReload.LazyChunk(() =>
      Promise.resolve({ default: LazySampleDialog }),
    );
    const embeddedCardCControl = makeDialogControl(false);

    // 1. `OverlayA` (`backEntry=true`) opens first.
    render(LazyDialogHarness, {
      props: {
        chunk: overlayAChunk,
        control: overlayAControl,
        backEntry: true,
        label: 'OverlayA',
      },
    });
    expect(await screen.findByText('OverlayA')).toBeInTheDocument();

    // 2. `PendingB` (`backEntry=true`) opens while `OverlayA` is open.
    render(LazyDialogHarness, {
      props: {
        chunk: pendingBChunk,
        control: pendingBControl,
        backEntry: true,
        label: 'PendingB',
      },
    });
    pendingBControl.open = true;
    flushSync();

    // 3. `OverlayA` closes, then `EmbeddedCardC` (`backEntry=true`, `cardDialog=true`) opens on top.
    overlayAControl.open = false;
    flushSync();
    await waitFor(() => {
      expect(screen.queryByText('OverlayA')).toBeNull();
    });

    render(LazyDialogHarness, {
      props: {
        chunk: embeddedCardCChunk,
        control: embeddedCardCControl,
        backEntry: true,
        label: 'EmbeddedCardC',
        cardDialog: true,
      },
    });
    embeddedCardCControl.open = true;
    flushSync();
    expect(await screen.findByText('EmbeddedCardC')).toBeInTheDocument();

    // 4. First Escape MUST close `EmbeddedCardC` (not `PendingB`), because `EmbeddedCardC` has `backEntry=true`!
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(pendingBControl.open).toBe(true);
    await waitFor(() => {
      expect(embeddedCardCControl.open).toBe(false);
      expect(screen.queryByText('EmbeddedCardC')).toBeNull();
    });

    // 5. Second Escape now cancels `PendingB`.
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(pendingBControl.open).toBe(false);
  });

  it('supports idempotent silent LazyChunk.prefetch() and upgrades cleanly when ensure() is called mid-flight', async () => {
    const staleSpy = vi.spyOn(chunkReload.staleBuild, 'check').mockResolvedValue(false);

    // 1. Silent prefetch failure does not set failed/loading or trigger staleBuild probe; repeat prefetch is a no-op.
    const first = deferred<{ default: typeof LazySampleDialog }>();
    const second = deferred<{ default: typeof LazySampleDialog }>();
    let calls = 0;
    const load = vi.fn(() => {
      calls += 1;
      return calls === 1 ? first.promise : second.promise;
    });
    const chunk = new chunkReload.LazyChunk(load);
    chunk.load();
    chunk.load();
    expect(load).toHaveBeenCalledTimes(1);
    expect(chunk.loading).toBe(false);

    first.reject(new Error('offline during hover'));
    await settle();
    expect(chunk.failed).toBe(false);
    expect(staleSpy).not.toHaveBeenCalled();

    // Repeated hover after failed prefetch does not spam fetches.
    chunk.load();
    expect(load).toHaveBeenCalledTimes(1);

    // Explicit ensure() retries and surfaces errors properly.
    chunk.ensure();
    expect(load).toHaveBeenCalledTimes(2);
    expect(chunk.loading).toBe(true);
    second.resolve({ default: LazySampleDialog });
    await settle();
    expect(chunk.value).toBe(LazySampleDialog);
    expect(chunk.failed).toBe(false);

    // 2. Calling ensure() while prefetch() is still in flight avoids duplicate fetch and surfaces rejection.
    const inflight = deferred<{ default: typeof LazySampleDialog }>();
    const load2 = vi.fn(() => inflight.promise);
    const chunk2 = new chunkReload.LazyChunk(load2);
    chunk2.prefetch();
    chunk2.ensure();
    expect(load2).toHaveBeenCalledTimes(1);
    expect(chunk2.loading).toBe(true);
    inflight.reject(new Error('dropped after click'));
    await settle();
    expect(chunk2.failed).toBe(true);
    expect(staleSpy).toHaveBeenCalledTimes(1);
  });
});
