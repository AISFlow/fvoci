/**
 * Code formatting worker backed by `tidyrs-wasm`.
 *
 * Loaded lazily via `?worker` only when the user first invokes Format / Tidy.
 * Inside a Web Worker, fetches the memory-capped `virtual:tidy-wasm` asset
 * once, verifies its `\0asm` header, and initializes `tidyrs-wasm` before
 * signaling readiness. In Node (Vitest), `tidyrs-wasm` loads synchronously, so
 * `formatCodeSync` can be tested directly without spawning a worker.
 */
import init, { format } from 'tidyrs-wasm';
import wasmUrl from 'virtual:tidy-wasm';

import type { TidyLanguage } from './code-languages.ts';
import type { TidyRequest, TidyResult, TidyWorkerMessage } from './code-tidy-types.ts';

const WASM_MAGIC = [0x00, 0x61, 0x73, 0x6d];
const PANIC_MESSAGE = /unreachable|out of memory|panicked at/i;

/** Whether an error indicates a trapped/poisoned WASM runtime rather than source syntax. */
export function isFatalFormatterError(error: unknown, message: string): boolean {
  return (
    error instanceof WebAssembly.RuntimeError ||
    error instanceof RangeError ||
    error instanceof TypeError ||
    PANIC_MESSAGE.test(message)
  );
}

interface TidyErrorLike {
  loc?: {
    start?: {
      line?: unknown;
      column?: unknown;
    };
  };
}

function errorLocation(error: unknown): { line: number; column: number } | undefined {
  if (typeof error !== 'object' || error === null) return undefined;
  const start = (error as TidyErrorLike).loc?.start;
  const line = start?.line;
  const column = start?.column;
  if (
    typeof line === 'number' &&
    typeof column === 'number' &&
    Number.isInteger(line) &&
    Number.isInteger(column) &&
    line >= 1 &&
    column >= 1
  ) {
    return { line, column };
  }
  return undefined;
}

/**
 * Formats one code block synchronously once WASM is initialized.
 * Strips the single trailing line feed `tidyrs-wasm` appends so ProseMirror
 * code blocks do not gain an empty trailing line and remain idempotent —
 * except in YAML when the input itself ended with `\n` (preserving block
 * scalar trailing-newline semantics).
 */
export function formatCodeSync(lang: TidyLanguage, text: string): TidyResult {
  if (text === '') return { ok: true, text: '' };
  try {
    const raw = format(text, { lang, eol: 'lf' });
    const keepTrailingNewline = lang === 'yaml' && text.endsWith('\n');
    const formatted = !keepTrailingNewline && raw.endsWith('\n') ? raw.slice(0, -1) : raw;
    return { ok: true, text: formatted };
  } catch (error: unknown) {
    const message = error instanceof Error ? error.message : String(error);
    if (isFatalFormatterError(error, message)) {
      return { ok: false, reason: 'unavailable', error: message };
    }
    const loc = errorLocation(error);
    return {
      ok: false,
      reason: 'syntax',
      error: message,
      ...(loc ? { line: loc.line, column: loc.column } : {}),
    };
  }
}

/** Handles one worker request; exported for direct unit testing without a worker. */
export function answerTidy(request: TidyRequest): TidyWorkerMessage {
  return { kind: 'answer', id: request.id, ...formatCodeSync(request.lang, request.text) };
}

let initPromise: Promise<void> | undefined;

async function ensureWasmReady(): Promise<void> {
  initPromise ??= (async () => {
    // eslint-disable-next-line fvoci/no-direct-server -- same-origin hashed WASM asset emitted by Vite
    const response = await fetch(wasmUrl, { credentials: 'omit' });
    if (!response.ok) {
      throw new Error(`tidy wasm fetch failed: ${String(response.status)}`);
    }
    const bytes = await response.arrayBuffer();
    const header = new Uint8Array(bytes, 0, Math.min(WASM_MAGIC.length, bytes.byteLength));
    if (!WASM_MAGIC.every((byte, index) => header[index] === byte)) {
      throw new Error('tidy wasm asset is not valid WebAssembly');
    }
    await init({ module_or_path: bytes });
  })().catch((error: unknown) => {
    initPromise = undefined;
    throw error;
  });
  await initPromise;
}

// In a dedicated Web Worker (and only there), global scope exposes `importScripts`.
if (typeof self !== 'undefined' && 'importScripts' in self) {
  const ready = ensureWasmReady();
  self.addEventListener('message', (event: MessageEvent<TidyRequest>) => {
    const request = event.data;
    void ready.then(
      () => {
        self.postMessage(answerTidy(request));
      },
      (error: unknown) => {
        const message = error instanceof Error ? error.message : String(error);
        const answer: TidyWorkerMessage = {
          kind: 'answer',
          id: request.id,
          ok: false,
          reason: 'unavailable',
          error: message,
        };
        self.postMessage(answer);
      },
    );
  });
  void ready.then(
    () => {
      const msg: TidyWorkerMessage = { kind: 'ready' };
      self.postMessage(msg);
    },
    (error: unknown) => {
      const msg: TidyWorkerMessage = {
        kind: 'init-error',
        error: error instanceof Error ? error.message : String(error),
      };
      self.postMessage(msg);
    },
  );
}
