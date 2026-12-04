/**
 * On-demand local code formatter backed by a lazy Web Worker (`code-tidy-worker.ts`).
 *
 * Neither the worker nor `tidyrs-wasm` is fetched until the user actually
 * invokes formatting for a supported language. Requests run one at a time
 * under a per-request timeout (`TIDY_TIMEOUT_MS`); a hung or trapped worker is
 * terminated and freshly re-spawned on the next request so extreme input never
 * freezes the page.
 */
import { tidyLanguageOf, type TidyLanguage } from './code-languages.ts';
import type { TidyResult, TidyWorkerMessage } from './code-tidy-types.ts';

export { tidyLanguageOf, type TidyLanguage } from './code-languages.ts';
export type { TidyFailureReason, TidyResult } from './code-tidy-types.ts';

/** Maximum time one formatting request may run once the worker is ready, in milliseconds. */
export const TIDY_TIMEOUT_MS = 5_000;

/** Maximum time the worker may take to load, start, and instantiate WASM, in milliseconds. */
export const TIDY_INIT_TIMEOUT_MS = 30_000;

/** Maximum input size sent to the formatter worker, in UTF-8 bytes (512 KiB). */
export const TIDY_INPUT_LIMIT_BYTES = 512 * 1024;

/** Pluggable formatter backend; the app uses the lazy worker, tests can inject an in-process one. */
export interface TidyFormatter {
  ready(): Promise<boolean>;
  format(lang: TidyLanguage, text: string): Promise<TidyResult>;
  stop(): void;
}

/** Configuration for `createWorkerTidyFormatter` (primarily for testing worker lifecycle). */
export interface WorkerTidyOptions {
  loadWorker?: () => Promise<new () => Worker>;
  initTimeoutMs?: number;
}

/** Options accepted by `formatCode`. */
export interface FormatCodeOptions {
  timeoutMs?: number;
  signal?: AbortSignal;
}

type PendingResolve = (result: TidyResult) => void;

const utf8Encoder = new TextEncoder();

function exceedsInputLimit(text: string): boolean {
  // Each UTF-16 code unit encodes to at most 3 UTF-8 bytes.
  if (text.length * 3 <= TIDY_INPUT_LIMIT_BYTES) return false;
  return utf8Encoder.encode(text).byteLength > TIDY_INPUT_LIMIT_BYTES;
}

function isTidyResult(value: unknown): value is TidyResult {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (candidate.ok === true) return typeof candidate.text === 'string';
  if (candidate.ok === false) {
    return (
      typeof candidate.error === 'string' &&
      (candidate.reason === 'syntax' ||
        candidate.reason === 'timeout' ||
        candidate.reason === 'unavailable' ||
        candidate.reason === 'unsupported')
    );
  }
  return false;
}

function toTidyAnswer(data: TidyWorkerMessage): TidyResult {
  if (!isTidyResult(data)) {
    return { ok: false, reason: 'unavailable', error: 'Invalid formatter response' };
  }
  if (data.ok) return { ok: true, text: data.text };
  return {
    ok: false,
    reason: data.reason,
    error: data.error,
    ...(data.line !== undefined && data.column !== undefined
      ? { line: data.line, column: data.column }
      : {}),
  };
}

const defaultLoadWorker = (): Promise<new () => Worker> =>
  import('./code-tidy-worker.ts?worker').then(({ default: TidyWorker }) => TidyWorker);

/** Runs `tidyrs-wasm` inside a dedicated same-origin Web Worker. */
class WorkerTidyFormatter implements TidyFormatter {
  readonly #loadWorker: () => Promise<new () => Worker>;
  readonly #initTimeoutMs: number;
  #workerPromise: Promise<Worker | undefined> | undefined;
  #activeWorker: Worker | undefined;
  #cancelBoot: (() => void) | undefined;
  #bootToken = 0;
  readonly #waiting = new Map<number, PendingResolve>();
  #lastId = 0;

  constructor(options: WorkerTidyOptions = {}) {
    this.#loadWorker = options.loadWorker ?? defaultLoadWorker;
    this.#initTimeoutMs = options.initTimeoutMs ?? TIDY_INIT_TIMEOUT_MS;
  }

  #attachWorker(worker: Worker, finish: (started: Worker | undefined) => void): void {
    worker.addEventListener('message', (event: MessageEvent<TidyWorkerMessage>) => {
      if (this.#activeWorker !== worker) return;
      const data = event.data;
      if (data.kind === 'ready') {
        finish(worker);
        return;
      }
      if (data.kind === 'init-error') {
        finish(undefined);
        this.#failPending(data.error);
        return;
      }
      const pending = this.#waiting.get(data.id);
      this.#waiting.delete(data.id);
      pending?.(toTidyAnswer(data));
    });

    const onFatal = (): void => {
      if (this.#activeWorker !== worker) return;
      finish(undefined);
      this.stop();
    };
    worker.addEventListener('error', onFatal);
    worker.addEventListener('messageerror', onFatal);
  }

  #start(): Promise<Worker | undefined> {
    if (this.#workerPromise) return this.#workerPromise;
    const token = (this.#bootToken += 1);
    const starting = new Promise<Worker | undefined>((resolveReady) => {
      let settled = false;
      let bootedWorker: Worker | undefined;

      const finish = (started: Worker | undefined): void => {
        if (settled) return;
        settled = true;
        clearTimeout(initTimer);
        if (this.#cancelBoot === cancel) this.#cancelBoot = undefined;
        if (!started) {
          if (bootedWorker) {
            bootedWorker.terminate();
            if (this.#activeWorker === bootedWorker) this.#activeWorker = undefined;
          }
          if (this.#workerPromise === starting) this.#workerPromise = undefined;
        }
        resolveReady(started);
      };

      const cancel = (): void => {
        finish(undefined);
      };
      this.#cancelBoot = cancel;

      // Deadline starts before dynamic `import()` so a stalled chunk download unblocks cleanly.
      const initTimer = setTimeout(() => {
        if (this.#bootToken !== token) return;
        if (bootedWorker && this.#activeWorker !== bootedWorker) return;
        finish(undefined);
        this.#failPending('Formatter initialization timed out');
      }, this.#initTimeoutMs);

      void this.#loadWorker().then(
        (TidyWorker) => {
          if (settled || this.#bootToken !== token) return;
          let worker: Worker;
          try {
            worker = new TidyWorker();
          } catch {
            finish(undefined);
            return;
          }
          if (this.#bootToken !== token) {
            worker.terminate();
            return;
          }
          bootedWorker = worker;
          this.#activeWorker = worker;
          this.#attachWorker(worker, finish);
        },
        () => {
          if (this.#bootToken !== token) return;
          finish(undefined);
        },
      );
    });
    this.#workerPromise = starting;
    return starting;
  }

  #failPending(error: string): void {
    for (const resolve of this.#waiting.values()) {
      resolve({ ok: false, reason: 'unavailable', error });
    }
    this.#waiting.clear();
  }

  async ready(): Promise<boolean> {
    return (await this.#start()) !== undefined;
  }

  async format(lang: TidyLanguage, text: string): Promise<TidyResult> {
    const worker = await this.#start();
    if (!worker || this.#activeWorker !== worker) {
      return { ok: false, reason: 'unavailable', error: 'Formatter worker unavailable' };
    }
    const id = (this.#lastId += 1);
    return new Promise((resolve) => {
      this.#waiting.set(id, resolve);
      try {
        worker.postMessage({ id, lang, text });
      } catch (error: unknown) {
        this.#waiting.delete(id);
        const message = error instanceof Error ? error.message : String(error);
        resolve({ ok: false, reason: 'unavailable', error: message });
      }
    });
  }

  stop(): void {
    this.#bootToken += 1;
    const cancelBoot = this.#cancelBoot;
    const promise = this.#workerPromise;
    const worker = this.#activeWorker;
    this.#cancelBoot = undefined;
    this.#workerPromise = undefined;
    this.#activeWorker = undefined;
    cancelBoot?.();
    worker?.terminate();
    void promise?.then((started) => {
      if (started && started !== worker) started.terminate();
    });
    this.#failPending('Formatter stopped');
  }
}

/** Creates a worker-backed formatter; exported so lifecycle tests can supply a custom loader/timeout. */
export function createWorkerTidyFormatter(options?: WorkerTidyOptions): TidyFormatter {
  return new WorkerTidyFormatter(options);
}

let activeFormatter: TidyFormatter | undefined;

/** Replaces the worker formatter for tests; pass `undefined` to restore the default lazy worker. */
export function useTidyFormatter(given: TidyFormatter | undefined): void {
  activeFormatter?.stop();
  activeFormatter = given;
}

interface TidyJob {
  lang: TidyLanguage;
  text: string;
  timeoutMs: number;
  signal?: AbortSignal;
  cleanup?: () => void;
  resolve: (result: TidyResult) => void;
}

const queue: TidyJob[] = [];
let pumping = false;

const cancelledResult = (): TidyResult => ({
  ok: false,
  reason: 'unavailable',
  error: 'Formatting cancelled',
});

async function runJob(job: TidyJob): Promise<TidyResult> {
  if (job.signal?.aborted) return cancelledResult();
  activeFormatter ??= createWorkerTidyFormatter();
  const working = activeFormatter;
  if (!(await working.ready())) {
    return { ok: false, reason: 'unavailable', error: 'Formatter worker unavailable' };
  }
  if (job.signal?.aborted) return cancelledResult();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timedOut = new Promise<'timeout'>((resolve) => {
    timer = setTimeout(() => {
      resolve('timeout');
    }, job.timeoutMs);
  });
  let outcome: TidyResult | 'timeout';
  try {
    outcome = await Promise.race([working.format(job.lang, job.text), timedOut]);
  } finally {
    clearTimeout(timer);
  }
  if (outcome === 'timeout') {
    working.stop();
    return { ok: false, reason: 'timeout', error: 'Formatting timed out' };
  }
  if (!outcome.ok && outcome.reason === 'unavailable') {
    // Discard potentially poisoned WASM instance so the next request spawns cleanly.
    working.stop();
  }
  return outcome;
}

async function pump(): Promise<void> {
  if (pumping) return;
  pumping = true;
  try {
    for (let job = queue.shift(); job; job = queue.shift()) {
      job.cleanup?.();
      if (job.signal?.aborted) {
        job.resolve(cancelledResult());
        continue;
      }
      let result: TidyResult;
      try {
        result = await runJob(job);
      } catch (error: unknown) {
        activeFormatter?.stop();
        const message = error instanceof Error ? error.message : String(error);
        result = { ok: false, reason: 'unavailable', error: message };
      }
      job.resolve(result);
    }
  } finally {
    pumping = false;
    if (queue.length > 0) void pump();
  }
}

/**
 * Formats `text` using the local `tidyrs-wasm` worker for `storedLanguage`.
 * Returns early without starting the worker for unsupported languages, empty
 * text, oversized inputs (`TIDY_INPUT_LIMIT_BYTES`), or an aborted signal.
 */
export function formatCode(
  storedLanguage: unknown,
  text: string,
  options: number | FormatCodeOptions = TIDY_TIMEOUT_MS,
): Promise<TidyResult> {
  const timeoutMs = typeof options === 'number' ? options : (options.timeoutMs ?? TIDY_TIMEOUT_MS);
  const signal = typeof options === 'number' ? undefined : options.signal;
  const lang = tidyLanguageOf(storedLanguage);
  if (!lang) {
    return Promise.resolve({
      ok: false,
      reason: 'unsupported',
      error: 'Unsupported language',
    });
  }
  if (text === '') return Promise.resolve({ ok: true, text: '' });
  if (signal?.aborted) return Promise.resolve(cancelledResult());
  if (exceedsInputLimit(text)) {
    return Promise.resolve({
      ok: false,
      reason: 'unavailable',
      error: 'Code block exceeds formatter size limit',
    });
  }
  return new Promise((resolve) => {
    const job: TidyJob = { lang, text, timeoutMs, signal, resolve };
    if (signal) {
      const onAbort = (): void => {
        const index = queue.indexOf(job);
        if (index !== -1) {
          queue.splice(index, 1);
          job.cleanup?.();
          resolve(cancelledResult());
        }
      };
      signal.addEventListener('abort', onAbort, { once: true });
      job.cleanup = () => {
        signal.removeEventListener('abort', onAbort);
      };
    }
    queue.push(job);
    void pump();
  });
}
