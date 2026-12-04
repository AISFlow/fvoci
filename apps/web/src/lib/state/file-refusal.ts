/**
 * Why the server refused a version of a file (file-versions.ts): read alike
 * wherever versions are written, from a card's attachment or from the
 * document studio.
 */
import type { WriteRefusal } from '../file-viewer/versions.svelte.ts';

import { FILE_VERSION_STALE } from './file-versions.ts';
import { isBackendError } from './problems.ts';

/**
 * Why the server refused a version: the file got a newer one meanwhile, the
 * version to go back to is kept no more, or the file picked cannot be one.
 */
export function versionRefusal(error: unknown): WriteRefusal {
  if (!isBackendError(error)) return 'failed';
  if (error.reason === FILE_VERSION_STALE) return 'stale';
  if (error.status === 404) return 'gone';
  return error.status === 400 ? 'unusable' : 'failed';
}
