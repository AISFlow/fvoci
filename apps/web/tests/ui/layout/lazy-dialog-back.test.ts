/**
 * Back-button handling across `LazyDialog` loading, failure, and child-dialog
 * handoff (`LazyDialog.svelte`, `layout/back.svelte.ts`).
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { flushSync, tick } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { LazyChunk } from '$lib/chunk-reload.svelte.ts';
import { isOverlayEntry, releaseOverlayEntries } from '$lib/layout/back.svelte.ts';

import LazyDialogBackHarness from './LazyDialogBackHarness.svelte';
import SearchDialogBackHarness from './SearchDialogBackHarness.svelte';

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 25));

beforeEach(() => {
  history.replaceState(null, '', '/w/t/courses/c1');
});

afterEach(async () => {
  cleanup();
  await settle();
});

describe('LazyDialog back navigation while chunk is pending, failed, or handed off', () => {
  it('closes the pending LazyDialog on Back without navigating away, and adds no duplicate entry when the chunk resolves afterward', async () => {
    let resolveChunk: ((mod: { default: unknown }) => void) | undefined;
    const chunk = new LazyChunk<unknown>(
      () =>
        new Promise<{ default: unknown }>((resolve) => {
          resolveChunk = resolve;
        }),
    );

    render(LazyDialogBackHarness, { props: { chunk } });
    await fireEvent.click(screen.getByTestId('open-lazy-dialog'));
    flushSync();

    // While the chunk promise is still pending, an overlay history entry is already registered.
    expect(isOverlayEntry(history.state)).toBe(true);
    expect(screen.getByTestId('lazy-open-state')).toHaveTextContent('true');

    // Pressing Back while still downloading closes `open` and stays on the course URL.
    history.back();
    await settle();
    expect(screen.getByTestId('lazy-open-state')).toHaveTextContent('false');
    expect(location.pathname).toBe('/w/t/courses/c1');
    expect(isOverlayEntry(history.state)).toBe(false);

    // Chunk finishes downloading later while closed — must NOT reopen or push a stray entry.
    const childMod = await import('./LazyBackChildDialog.svelte');
    resolveChunk?.(childMod);
    await tick();
    await settle();
    expect(screen.getByTestId('lazy-open-state')).toHaveTextContent('false');
    expect(isOverlayEntry(history.state)).toBe(false);
  });

  it('hands off the single history entry to the mounted child closeOnBack without duplicate pushState or history.back churn', async () => {
    let resolveChunk: ((mod: { default: unknown }) => void) | undefined;
    const chunk = new LazyChunk<unknown>(
      () =>
        new Promise<{ default: unknown }>((resolve) => {
          resolveChunk = resolve;
        }),
    );

    const pushSpy = vi.spyOn(history, 'pushState');
    const backSpy = vi.spyOn(history, 'back');
    try {
      render(LazyDialogBackHarness, { props: { chunk } });
      await fireEvent.click(screen.getByTestId('open-lazy-dialog'));
      flushSync();
      expect(pushSpy).toHaveBeenCalledTimes(1);
      expect(backSpy).toHaveBeenCalledTimes(0);

      // Resolve chunk while dialog is open: child mounts and claims the SAME history entry.
      const childMod = await import('./LazyBackChildDialog.svelte');
      resolveChunk?.(childMod);
      await waitFor(() => {
        expect(screen.getByTestId('lazy-child-dialog')).toBeInTheDocument();
      });
      expect(pushSpy).toHaveBeenCalledTimes(1);
      expect(backSpy).toHaveBeenCalledTimes(0);
      expect(isOverlayEntry(history.state)).toBe(true);

      // Pressing Back once invokes child's close callback and removes the single overlay entry.
      history.back();
      await settle();
      await waitFor(() => {
        expect(screen.getByTestId('lazy-open-state')).toHaveTextContent('false');
        expect(screen.getByTestId('child-back-closes')).toHaveTextContent('1');
      });
      expect(location.pathname).toBe('/w/t/courses/c1');
      expect(isOverlayEntry(history.state)).toBe(false);
    } finally {
      pushSpy.mockRestore();
      backSpy.mockRestore();
    }
  });

  it('registers no overlay history entry when backEntry={false}', async () => {
    const chunk = new LazyChunk<unknown>(() => new Promise(() => undefined));
    const pushSpy = vi.spyOn(history, 'pushState');
    try {
      render(LazyDialogBackHarness, { props: { chunk, backEntry: false } });
      await fireEvent.click(screen.getByTestId('open-lazy-dialog'));
      flushSync();
      expect(pushSpy).not.toHaveBeenCalled();
      expect(isOverlayEntry(history.state)).toBe(false);
    } finally {
      pushSpy.mockRestore();
    }
  });

  it('closes a handler-less lazy dialog on Back on both its first opening and subsequent openings', async () => {
    const chunk = new LazyChunk<unknown>(() => import('./LazyBackHandlerlessDialog.svelte'));

    render(LazyDialogBackHarness, { props: { chunk } });

    // 1st opening (chunk loads asynchronously, child has no `closeOnBack` of its own).
    await fireEvent.click(screen.getByTestId('open-lazy-dialog'));
    await screen.findByTestId('lazy-handlerless-dialog');
    expect(isOverlayEntry(history.state)).toBe(true);

    history.back();
    await settle();
    await waitFor(() => {
      expect(screen.getByTestId('lazy-open-state')).toHaveTextContent('false');
    });
    expect(location.pathname).toBe('/w/t/courses/c1');
    expect(isOverlayEntry(history.state)).toBe(false);

    // 2nd opening (chunk is already loaded; LazyDialog must still push and manage the Back entry).
    await fireEvent.click(screen.getByTestId('open-lazy-dialog'));
    await screen.findByTestId('lazy-handlerless-dialog');
    expect(isOverlayEntry(history.state)).toBe(true);

    history.back();
    await settle();
    await waitFor(() => {
      expect(screen.getByTestId('lazy-open-state')).toHaveTextContent('false');
    });
    expect(location.pathname).toBe('/w/t/courses/c1');
    expect(isOverlayEntry(history.state)).toBe(false);

    // 3rd opening closed via button removes the overlay history entry cleanly.
    await fireEvent.click(screen.getByTestId('open-lazy-dialog'));
    await screen.findByTestId('lazy-handlerless-dialog');
    expect(isOverlayEntry(history.state)).toBe(true);
    await fireEvent.click(screen.getByTestId('close-handlerless-dialog'));
    await settle();
    expect(screen.getByTestId('lazy-open-state')).toHaveTextContent('false');
    expect(isOverlayEntry(history.state)).toBe(false);
  });

  it('pushes a fresh live Back entry when releaseOverlayEntries() cleared the pending entry before the child mounted', async () => {
    let resolveChunk: ((mod: { default: unknown }) => void) | undefined;
    const chunk = new LazyChunk<unknown>(
      () =>
        new Promise<{ default: unknown }>((resolve) => {
          resolveChunk = resolve;
        }),
    );

    render(LazyDialogBackHarness, { props: { chunk } });
    await fireEvent.click(screen.getByTestId('open-lazy-dialog'));
    flushSync();
    expect(isOverlayEntry(history.state)).toBe(true);

    // Simulate router navigation releasing all active overlay entries while the chunk is still loading.
    expect(releaseOverlayEntries()).toBe(1);
    history.replaceState(null, '', '/w/t/courses/c2');
    expect(isOverlayEntry(history.state)).toBe(false);

    // Chunk finishes loading while `open` is still true: `claim()` drops the stale released `held`
    // entry so the child pushes its own live entry.
    const childMod = await import('./LazyBackChildDialog.svelte');
    resolveChunk?.(childMod);
    await waitFor(() => {
      expect(screen.getByTestId('lazy-child-dialog')).toBeInTheDocument();
    });
    expect(isOverlayEntry(history.state)).toBe(true);

    // Pressing Back closes the child dialog and stays on `/w/t/courses/c2`.
    history.back();
    await settle();
    await waitFor(() => {
      expect(screen.getByTestId('lazy-open-state')).toHaveTextContent('false');
      expect(screen.getByTestId('child-back-closes')).toHaveTextContent('1');
    });
    expect(location.pathname).toBe('/w/t/courses/c2');
    expect(isOverlayEntry(history.state)).toBe(false);
  });

  it('registers an overlay Back entry while SearchDialog is loading SearchDialogBody and pushes once on cached reopen', async () => {
    const pushSpy = vi.spyOn(history, 'pushState');
    try {
      render(SearchDialogBackHarness);
      await fireEvent.click(screen.getByTestId('open-search-dialog'));
      flushSync();

      // Synchronously before the dynamic import of `SearchDialogBody.svelte` resolves,
      // `LazyDialog` has already registered the overlay history entry.
      expect(screen.queryByRole('combobox')).toBeNull();
      expect(isOverlayEntry(history.state)).toBe(true);
      expect(pushSpy).toHaveBeenCalledTimes(1);

      // Pressing Back while still loading closes SearchDialog and stays on `/w/t/courses/c1`.
      history.back();
      await settle();
      expect(screen.getByTestId('search-open-state')).toHaveTextContent('false');
      expect(location.pathname).toBe('/w/t/courses/c1');
      expect(isOverlayEntry(history.state)).toBe(false);

      // Wait for `SearchDialogBody.svelte` to finish loading in the background; stays closed.
      await settle();
      expect(screen.getByTestId('search-open-state')).toHaveTextContent('false');
      expect(isOverlayEntry(history.state)).toBe(false);

      // Re-open with `SearchDialogBody` already cached: pushes exactly 1 history entry total.
      pushSpy.mockClear();
      await fireEvent.click(screen.getByTestId('open-search-dialog'));
      await screen.findByRole('combobox');
      expect(pushSpy).toHaveBeenCalledTimes(1);
      expect(isOverlayEntry(history.state)).toBe(true);

      history.back();
      await settle();
      await waitFor(() => {
        expect(screen.getByTestId('search-open-state')).toHaveTextContent('false');
      });
      expect(location.pathname).toBe('/w/t/courses/c1');
      expect(isOverlayEntry(history.state)).toBe(false);
    } finally {
      pushSpy.mockRestore();
    }
  });
});
