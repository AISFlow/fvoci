/**
 * Lazy chunk loading and stale-deployment detection (`BoardPage.newVersion`).
 *
 * When a dynamic `import()` fails in an open tab after a new deployment,
 * `noteChunkFailure()` fetches `index.html` (`cache: 'no-store'`) and compares
 * its entry `<script type="module" src>` with the current document's script.
 * When a newer build is live, active collaborative Yjs rooms are settled first
 * (`settleActiveBodies()`) before exposing the 1-click reload banner.
 */

import { buildUrl, normalizeBasePath } from './logic/urls.ts';

/** The base path the server filled into index.html (`meta[name="fvoci:base"]`); empty at the site root. */
export function readBasePath(document: Document): string {
  const raw = document.querySelector('meta[name="fvoci:base"]')?.getAttribute('content') ?? '';
  // Served as a plain file (the development server), the placeholder is still there.
  return raw.startsWith('{{') ? '' : normalizeBasePath(raw);
}

// eslint-disable-next-line svelte/prefer-svelte-reactivity -- internal callback registry, not read in templates
const bodySettlers = new Set<() => Promise<void>>();

const BEFORE_UNLOAD_GRACE_MS = 1_500;

let pageHidden = false;
let pendingBeforeUnload: Event | undefined;
let beforeUnloadUntil = 0;

function clearTransientUnload(): void {
  pendingBeforeUnload = undefined;
  beforeUnloadUntil = 0;
}

function isCanceledBeforeUnload(event: Event): boolean {
  return event.defaultPrevented;
}

function isPageUnloading(): boolean {
  if (pageHidden) return true;
  if (pendingBeforeUnload && isCanceledBeforeUnload(pendingBeforeUnload)) {
    clearTransientUnload();
    return false;
  }
  if (beforeUnloadUntil > 0 && performance.now() < beforeUnloadUntil) return true;
  clearTransientUnload();
  return false;
}

if (typeof window !== 'undefined') {
  window.addEventListener('beforeunload', (event) => {
    if (isCanceledBeforeUnload(event)) return;
    pendingBeforeUnload = event;
    beforeUnloadUntil = performance.now() + BEFORE_UNLOAD_GRACE_MS;
    queueMicrotask(() => {
      if (pendingBeforeUnload && isCanceledBeforeUnload(pendingBeforeUnload)) {
        clearTransientUnload();
      }
    });
  });
  window.addEventListener('pagehide', () => {
    pageHidden = true;
  });
  window.addEventListener('pageshow', () => {
    pageHidden = false;
    clearTransientUnload();
  });
  window.addEventListener('focus', clearTransientUnload);
  window.addEventListener('pointerdown', clearTransientUnload, true);
  window.addEventListener('keydown', clearTransientUnload, true);
  if (typeof document !== 'undefined') {
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible') clearTransientUnload();
    });
  }
}

/** Registers an active collaborative body room so its buffered edits settle before reload. */
export function registerActiveBodySettler(settle: () => Promise<void>): () => void {
  bodySettlers.add(settle);
  return () => {
    bodySettlers.delete(settle);
  };
}

/** Flushes all open collaborative Yjs rooms (`DocRoom.settle()`). */
export async function settleActiveBodies(): Promise<void> {
  await Promise.allSettled([...bodySettlers].map((settle) => settle()));
}

class StaleBuildState {
  detected = $state(false);
  #checking: Promise<boolean> | undefined;

  resetForTests(): void {
    this.detected = false;
    this.#checking = undefined;
    pageHidden = false;
    clearTransientUnload();
  }

  check(): Promise<boolean> {
    if (this.detected) return Promise.resolve(true);
    if (isPageUnloading() || typeof document === 'undefined' || typeof fetch === 'undefined') {
      return Promise.resolve(false);
    }
    this.#checking ??= this.#probe().finally(() => {
      this.#checking = undefined;
    });
    return this.#checking;
  }

  async #probe(): Promise<boolean> {
    const currentSrc = entryScriptSrc(document);
    if (!currentSrc) return false;
    const base = readBasePath(document);
    try {
      const response = await fetch(buildUrl('/', base), {
        cache: 'no-store',
        credentials: 'same-origin',
        headers: { Accept: 'text/html' },
      });
      if (!response.ok) return false;
      const html = await response.text();
      const parsed = new DOMParser().parseFromString(html, 'text/html');
      const nextSrc = entryScriptSrc(parsed);
      if (!nextSrc || nextSrc === currentSrc) return false;
      await settleActiveBodies();
      this.detected = true;
      return true;
    } catch {
      return false;
    }
  }
}

function entryScriptSrc(root: ParentNode): string | undefined {
  const script = root.querySelector<HTMLScriptElement>('script[type="module"][src]');
  const raw = script?.getAttribute('src');
  if (!raw) return undefined;
  try {
    return new URL(raw, location.origin).pathname;
  } catch {
    return raw;
  }
}

export const staleBuild = new StaleBuildState();

/** Checks whether a failed dynamic `import()` was caused by a new deployment. */
export function noteChunkFailure(): Promise<boolean> {
  return staleBuild.check();
}

/** Settles any active collaborative bodies, then reloads into the new deployment. */
export async function reloadForNewVersion(): Promise<void> {
  await settleActiveBodies();
  location.reload();
}

/** Loads an on-demand helper module, probing for a stale deployment and reporting failures. */
export async function loadModule<M>(
  load: () => Promise<M>,
  onError?: (error: unknown) => void,
): Promise<M | undefined> {
  try {
    return await load();
  } catch (error) {
    if (!isPageUnloading()) void noteChunkFailure();
    onError?.(error);
    return undefined;
  }
}

/** Reactive wrapper for dynamically imported screen, view, or dialog components. */
export class LazyChunk<T> {
  value = $state.raw<T | undefined>(undefined);
  failed = $state(false);
  loading = $state(false);
  readonly #load: () => Promise<{ default: T }>;
  #inflight: Promise<void> | undefined;
  #prefetched = false;
  #wanted = false;

  constructor(load: () => Promise<{ default: T }>) {
    this.#load = load;
  }

  ensure(): void {
    this.#prefetched = true;
    this.#wanted = true;
    if (this.value) return;
    if (this.#inflight) {
      this.failed = false;
      this.loading = true;
      return;
    }
    this.failed = false;
    this.#fetch();
  }

  /**
   * Quietly warms the chunk once on pointer/focus intent without opening any
   * surface or flashing error state. If `ensure()` is called while a prefetch
   * is in flight, it upgrades the existing fetch without duplicating requests.
   */
  prefetch(): void {
    if (this.value || this.#inflight || this.#prefetched || this.failed) return;
    this.#prefetched = true;
    this.#fetch();
  }

  /** Idempotent warmup alias matching `editorChunk.load()` / `viewerChunk.load()`. */
  load(): void {
    this.prefetch();
  }

  /** Retries after a failure while keeping `failed` true until resolved so fallback UI does not flicker. */
  retry(): void {
    this.#prefetched = true;
    this.#wanted = true;
    if (this.value || this.#inflight) return;
    this.#fetch();
  }

  #fetch(): void {
    if (this.#wanted) this.loading = true;
    this.#inflight = this.#load()
      .then((mod) => {
        this.failed = false;
        this.value = mod.default;
      })
      .catch(() => {
        if (this.#wanted) {
          this.failed = true;
          if (!isPageUnloading()) void noteChunkFailure();
        }
      })
      .finally(() => {
        this.loading = false;
        this.#inflight = undefined;
        this.#wanted = false;
      });
  }
}
