/**
 * Shared `LazyChunk` singleton for `SearchDialogBody.svelte`, allowing both
 * `SearchDialog` and the top-bar search button's intent prefetch to share one
 * cached lazy load without statically pulling the dialog body into the shell.
 */
import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

export const searchDialogBodyChunk = new LazyChunk(() => import('./SearchDialogBody.svelte'));
