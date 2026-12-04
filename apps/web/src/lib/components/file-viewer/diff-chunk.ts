/**
 * Shared `LazyChunk` singleton for `FileVersionDiffDialog.svelte`, keeping the
 * diff dialog out of the initial boot, workspace shell, board, and file-viewer
 * chunks until the user first clicks Compare.
 */
import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

export const fileVersionDiffDialogChunk = new LazyChunk(
  () => import('./FileVersionDiffDialog.svelte'),
);
