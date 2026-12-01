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
});
