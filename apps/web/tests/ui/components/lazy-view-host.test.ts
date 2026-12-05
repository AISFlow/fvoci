/**
 * Lifecycle tests for `LazyView` and `BoardViewHost`:
 * - `LazyView` failure + `retry()` in-flight (`aria-busy="true"`, fallback DOM
 *   kept mounted without flicker, duplicate clicks ignored, focus kept across
 *   Retry -> Reload).
 * - `BoardViewHost` chunk rejection + Retry vs synchronous `mount()` errors.
 * - `BoardViewHost` `staleBuild.detected` Reload action without re-fetching.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import BoardViewHost from '../../../src/app/embedded/BoardViewHost.svelte';
import { Router } from '../../../src/app/router.svelte.ts';
import * as chunkReload from '$lib/chunk-reload.svelte.ts';
import { embeddedBoards } from '$lib/state/embedded-board.svelte.ts';

import { openFirstBoard } from '../../state/support.ts';
import LazySampleView from './LazySampleView.svelte';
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
});

afterEach(async () => {
  cleanup();
  chunkReload.staleBuild.resetForTests();
  vi.restoreAllMocks();
  await settle();
});

describe('LazyView retry and stale-build focus', () => {
  it('keeps fallback DOM mounted with aria-busy during retry, ignores duplicate clicks, and preserves focus into Reload', async () => {
    let attempt = deferred<{ default: typeof LazySampleView }>();
    const load = vi.fn(() => attempt.promise);
    const chunk = new chunkReload.LazyChunk(load);

    render(LazyViewHarness, { props: { chunk, fullPage: true } });
    expect(screen.getByRole('status')).toBeInTheDocument();
    expect(load).toHaveBeenCalledTimes(1);

    attempt.reject(new Error('network drop'));
    const alert = await screen.findByRole('alert');
    const button = screen.getByRole('button', { name: 'Try again' });
    button.focus();
    expect(document.activeElement).toBe(button);

    // Start a retry and click twice while in-flight: DOM stays mounted, aria-busy is set, only one retry fires.
    attempt = deferred<{ default: typeof LazySampleView }>();
    await fireEvent.click(button);
    await fireEvent.click(button);
    expect(load).toHaveBeenCalledTimes(2);
    expect(screen.getByRole('alert')).toBe(alert);
    expect(screen.getByRole('button', { name: 'Try again' })).toBe(button);
    expect(button).toHaveAttribute('aria-busy', 'true');
    expect(button).toHaveAttribute('aria-disabled', 'true');
    expect(document.activeElement).toBe(button);

    attempt.reject(new Error('still down'));
    await waitFor(() => {
      expect(button).not.toHaveAttribute('aria-busy');
    });
    expect(screen.getByRole('alert')).toBe(alert);
    expect(document.activeElement).toBe(button);

    // Late stale-build detection flips the same button to Reload without losing focus.
    chunkReload.staleBuild.detected = true;
    flushSync();
    expect(document.activeElement).toBe(button);
    expect(button).toHaveTextContent('Reload');

    // Reset stale flag and verify retry resolves into the view.
    chunkReload.staleBuild.detected = false;
    flushSync();
    attempt = deferred<{ default: typeof LazySampleView }>();
    await fireEvent.click(button);
    attempt.resolve({ default: LazySampleView });
    expect(await screen.findByTestId('loaded-view')).toBeInTheDocument();
    expect(load).toHaveBeenCalledTimes(3);
  });
});

describe('BoardViewHost chunk vs mount errors and stale-build reload', () => {
  it('draws a visible failure with Retry on chunk rejection, and lets mount errors propagate', async () => {
    const { workspace } = await openFirstBoard();
    const router = new Router('');
    const checkSpy = vi.spyOn(chunkReload.staleBuild, 'check').mockResolvedValue(false);

    let shouldFailImport = true;
    const loadEmbeddedView = vi.fn(async () => {
      await Promise.resolve();
      if (shouldFailImport) throw new Error('chunk fetch failed');
      return { default: LazySampleView as never };
    });

    render(BoardViewHost, { props: { workspace, router, loadEmbeddedView } });
    const host = embeddedBoards(workspace).host;
    if (!host) throw new Error('expected BoardViewHost');

    const place = document.createElement('div');
    document.body.append(place);
    const stop = host.mount(place, '01930000-0000-7000-8000-0000000b0001');

    await waitFor(() => {
      expect(place.querySelector('[role="alert"]')).not.toBeNull();
    });
    expect(checkSpy).toHaveBeenCalledTimes(1);

    shouldFailImport = false;
    const retryBtn = place.querySelector('button');
    if (!retryBtn) throw new Error('expected retry button');
    retryBtn.click();

    await waitFor(() => {
      expect(place.querySelector('[data-testid="loaded-view"]')).not.toBeNull();
    });
    stop();
    place.remove();

    // A synchronous error inside component mount does not call `staleBuild.check()` or draw chunk failure UI.
    checkSpy.mockClear();
    const brokenComponent = (() => {
      throw new Error('component bug');
    }) as never;
    cleanup();

    render(BoardViewHost, {
      props: {
        workspace,
        router,
        loadEmbeddedView: () => Promise.resolve({ default: brokenComponent }),
      },
    });
    const host2 = embeddedBoards(workspace).host;
    if (!host2) throw new Error('expected second BoardViewHost');
    const place2 = document.createElement('div');
    const caught: unknown[] = [];
    const onUnhandled = (reason: unknown): void => {
      caught.push(reason);
    };
    process.on('unhandledRejection', onUnhandled);
    try {
      const stop2 = host2.mount(place2, '01930000-0000-7000-8000-0000000b0001');
      await settle();
      expect(checkSpy).not.toHaveBeenCalled();
      expect(place2.querySelector('[role="alert"]')).toBeNull();
      expect(caught).toHaveLength(1);
      stop2();
    } finally {
      process.off('unhandledRejection', onUnhandled);
    }
  });

  it('switches the embedded view failure button to Reload and reloads instead of retrying when staleBuild is detected', async () => {
    const { workspace } = await openFirstBoard();
    const router = new Router('');
    const originalLocation = window.location;
    const reloadSpy = vi.fn();
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { origin: originalLocation.origin, reload: reloadSpy },
    });

    const loadEmbeddedView = vi.fn(() => Promise.reject(new Error('404 after deploy')));
    vi.spyOn(chunkReload.staleBuild, 'check').mockImplementation(async () => {
      await Promise.resolve();
      chunkReload.staleBuild.detected = true;
      return true;
    });

    const place = document.createElement('div');
    document.body.append(place);
    try {
      render(BoardViewHost, { props: { workspace, router, loadEmbeddedView } });
      const host = embeddedBoards(workspace).host;
      if (!host) throw new Error('expected BoardViewHost');

      const stop = host.mount(place, '01930000-0000-7000-8000-0000000b0001');
      await waitFor(() => {
        expect(place.querySelector('button')?.textContent).toBe('Reload');
      });
      expect(loadEmbeddedView).toHaveBeenCalledTimes(1);

      place.querySelector('button')?.click();
      await waitFor(() => {
        expect(reloadSpy).toHaveBeenCalledTimes(1);
      });
      // Clicking Reload never re-invokes `loadEmbeddedView`.
      expect(loadEmbeddedView).toHaveBeenCalledTimes(1);
      stop();
    } finally {
      place.remove();
      Object.defineProperty(window, 'location', { configurable: true, value: originalLocation });
    }
  });
});
