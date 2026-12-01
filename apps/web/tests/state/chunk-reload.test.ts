/**
 * Stale-deployment detection (`chunk-reload.svelte.ts`): compares the live
 * `index.html` module entry script against the current document's and settles
 * active Yjs bodies before raising `staleBuild.detected`.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  LazyChunk,
  noteChunkFailure,
  registerActiveBodySettler,
  staleBuild,
} from '$lib/chunk-reload.svelte.ts';

afterEach(() => {
  staleBuild.resetForTests();
  document.head.replaceChildren();
  document.body.replaceChildren();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setCurrentScript(src: string): void {
  const script = document.createElement('script');
  script.type = 'module';
  script.setAttribute('src', src);
  document.head.appendChild(script);
}

describe('stale deployment detection on chunk load failure', () => {
  it('stays quiet when index.html still points to the same entry script', async () => {
    setCurrentScript('/index-abc123.js');
    vi.stubGlobal('fetch', () =>
      Promise.resolve(
        new Response('<!doctype html><script type="module" src="/index-abc123.js"></script>', {
          headers: { 'Content-Type': 'text/html' },
        }),
      ),
    );
    expect(await noteChunkFailure()).toBe(false);
    expect(staleBuild.detected).toBe(false);
  });

  it('settles active collaborative bodies first and raises detected when a new build is deployed', async () => {
    setCurrentScript('/index-old111.js');
    const order: string[] = [];
    const unregister = registerActiveBodySettler(async () => {
      await Promise.resolve();
      order.push('settled');
      expect(staleBuild.detected).toBe(false);
    });
    vi.stubGlobal('fetch', () =>
      Promise.resolve(
        new Response('<!doctype html><script type="module" src="/index-new222.js"></script>', {
          headers: { 'Content-Type': 'text/html' },
        }),
      ),
    );

    expect(await noteChunkFailure()).toBe(true);
    order.push('detected');
    expect(order).toEqual(['settled', 'detected']);
    expect(staleBuild.detected).toBe(true);
    unregister();
  });

  it('probes under meta[name="fvoci:base"] when deployed on a subpath', async () => {
    const meta = document.createElement('meta');
    meta.setAttribute('name', 'fvoci:base');
    meta.setAttribute('content', '/boards/');
    document.head.appendChild(meta);
    setCurrentScript('/boards/index-old111.js');

    const requested: string[] = [];
    vi.stubGlobal('fetch', (input: string) => {
      requested.push(input);
      return Promise.resolve(
        new Response(
          '<!doctype html><script type="module" src="/boards/index-new222.js"></script>',
          { headers: { 'Content-Type': 'text/html' } },
        ),
      );
    });

    expect(await noteChunkFailure()).toBe(true);
    expect(requested).toEqual(['/boards/']);
    expect(staleBuild.detected).toBe(true);
  });

  it('skips probing index.html during page navigation unload (both LazyChunk catch and direct staleBuild.check)', async () => {
    setCurrentScript('/index-old111.js');
    const fetchSpy = vi.fn(() =>
      Promise.resolve(
        new Response('<!doctype html><script type="module" src="/index-new222.js"></script>', {
          headers: { 'Content-Type': 'text/html' },
        }),
      ),
    );
    vi.stubGlobal('fetch', fetchSpy);

    let rejectImport: ((reason?: unknown) => void) | undefined;
    const chunk = new LazyChunk(
      () =>
        new Promise<{ default: string }>((_resolve, reject) => {
          rejectImport = reject;
        }),
    );
    chunk.ensure();
    window.dispatchEvent(new Event('beforeunload'));
    expect(await staleBuild.check()).toBe(false);
    rejectImport?.(new TypeError('Fetch API cannot load module'));
    await Promise.resolve();
    await Promise.resolve();

    expect(chunk.failed).toBe(true);
    expect(fetchSpy).not.toHaveBeenCalled();
    expect(staleBuild.detected).toBe(false);

    // Genuine `pagehide` also suppresses `staleBuild.check()` until `pageshow`.
    staleBuild.resetForTests();
    window.dispatchEvent(new PageTransitionEvent('pagehide', { persisted: false }));
    expect(await staleBuild.check()).toBe(false);
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it('recovers synchronously when a later beforeunload listener cancels navigation (P4) or focus returns', async () => {
    setCurrentScript('/index-old111.js');
    const fetchSpy = vi.fn(() =>
      Promise.resolve(
        new Response('<!doctype html><script type="module" src="/index-new222.js"></script>', {
          headers: { 'Content-Type': 'text/html' },
        }),
      ),
    );
    vi.stubGlobal('fetch', fetchSpy);

    const guard = (event: Event): void => {
      event.preventDefault();
    };
    window.addEventListener('beforeunload', guard);
    try {
      window.dispatchEvent(new Event('beforeunload', { cancelable: true }));
    } finally {
      window.removeEventListener('beforeunload', guard);
    }

    // Even before any microtask, cancelled `beforeunload` does not silence failed chunks or `staleBuild.check()`.
    const chunk = new LazyChunk<string>(() => Promise.reject(new TypeError('chunk load error')));
    chunk.ensure();
    await vi.waitFor(() => {
      expect(chunk.failed).toBe(true);
      expect(staleBuild.detected).toBe(true);
    });
    expect(fetchSpy).toHaveBeenCalledTimes(1);

    staleBuild.resetForTests();
    window.dispatchEvent(new Event('beforeunload', { cancelable: true }));
    window.dispatchEvent(new Event('focus'));
    expect(await noteChunkFailure()).toBe(true);
    expect(fetchSpy).toHaveBeenCalledTimes(2);
  });

  it('preserves chunk.failed across bfcache pagehide/pageshow so retry recovers instead of spinning forever', async () => {
    setCurrentScript('/index-abc123.js');
    const fetchSpy = vi.fn(() =>
      Promise.resolve(
        new Response('<!doctype html><script type="module" src="/index-abc123.js"></script>', {
          headers: { 'Content-Type': 'text/html' },
        }),
      ),
    );
    vi.stubGlobal('fetch', fetchSpy);

    let attempts = 0;
    const chunk = new LazyChunk<string>(() => {
      attempts += 1;
      if (attempts === 1) return Promise.reject(new TypeError('aborted during pagehide'));
      return Promise.resolve({ default: 'LoadedView' });
    });

    window.dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }));
    chunk.ensure();
    await vi.waitFor(() => {
      expect(chunk.loading).toBe(false);
    });

    // Unload suppressed `index.html` probe, while keeping `failed === true` so `LazyView` shows Retry.
    expect(fetchSpy).not.toHaveBeenCalled();
    expect(chunk.failed).toBe(true);

    // Restored from bfcache: `retry()` loads the module cleanly.
    window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }));
    chunk.retry();
    await vi.waitFor(() => {
      expect(chunk.value).toBe('LoadedView');
    });
    expect(chunk.failed).toBe(false);
  });

  it('resumes stale-build probing on chunk failure after pagehide -> pageshow restoration (N4a)', async () => {
    setCurrentScript('/index-old111.js');
    const fetchSpy = vi.fn(() =>
      Promise.resolve(
        new Response('<!doctype html><script type="module" src="/index-new222.js"></script>', {
          headers: { 'Content-Type': 'text/html' },
        }),
      ),
    );
    vi.stubGlobal('fetch', fetchSpy);

    window.dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }));
    expect(await noteChunkFailure()).toBe(false);
    expect(fetchSpy).not.toHaveBeenCalled();

    // `pageshow` clears `pageHidden`, allowing subsequent chunk failures to probe `index.html`.
    window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }));
    const chunk = new LazyChunk<string>(() => Promise.reject(new TypeError('stale chunk 404')));
    chunk.ensure();
    await vi.waitFor(() => {
      expect(chunk.failed).toBe(true);
      expect(staleBuild.detected).toBe(true);
    });
    expect(fetchSpy).toHaveBeenCalledTimes(1);
  });

  it('recovers stale-build probing automatically once uncanceled beforeunload passes the 1,500ms grace window (N4b)', async () => {
    setCurrentScript('/index-old111.js');
    const fetchSpy = vi.fn(() =>
      Promise.resolve(
        new Response('<!doctype html><script type="module" src="/index-new222.js"></script>', {
          headers: { 'Content-Type': 'text/html' },
        }),
      ),
    );
    vi.stubGlobal('fetch', fetchSpy);

    let now = 1_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);

    // Uncanceled `beforeunload` (e.g. HTTP 204 / attachment download that leaves the document open).
    window.dispatchEvent(new Event('beforeunload', { cancelable: true }));
    now = 2_499;
    expect(await noteChunkFailure()).toBe(false);
    expect(fetchSpy).not.toHaveBeenCalled();

    // Past the 1,500ms grace window (`now >= 1_000 + 1_500`), probing recovers without any user event.
    now = 2_500;
    const chunk = new LazyChunk<string>(() => Promise.reject(new TypeError('stale chunk 404')));
    chunk.ensure();
    await vi.waitFor(() => {
      expect(chunk.failed).toBe(true);
      expect(staleBuild.detected).toBe(true);
    });
    expect(fetchSpy).toHaveBeenCalledTimes(1);
  });
});
