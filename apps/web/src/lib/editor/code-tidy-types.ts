/**
 * Shared protocol types between the main-thread formatter client (`code-tidy.ts`)
 * and the lazy Web Worker (`code-tidy-worker.ts`). Kept separate so `code-tidy.ts`
 * never statically imports the worker or `tidyrs-wasm`.
 */
import type { TidyLanguage } from './code-languages.ts';

/** Why a formatting attempt did not produce formatted output. */
export type TidyFailureReason = 'syntax' | 'timeout' | 'unavailable' | 'unsupported';

/** Outcome of formatting one code snippet. */
export type TidyResult =
  | { ok: true; text: string }
  | {
      ok: false;
      reason: TidyFailureReason;
      error: string;
      line?: number;
      column?: number;
    };

/** Request posted from the page to the tidy worker. */
export interface TidyRequest {
  id: number;
  lang: TidyLanguage;
  text: string;
}

/** Messages posted from the tidy worker back to the page. */
export type TidyWorkerMessage =
  | { kind: 'ready' }
  | { kind: 'init-error'; error: string }
  | ({ kind: 'answer'; id: number } & TidyResult);
