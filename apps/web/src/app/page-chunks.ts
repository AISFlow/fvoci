import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

/** Shared chunk handle so `App` and `WorkspacePane` can start fetching `BoardPage` in parallel. */
export const boardPageChunk = new LazyChunk(() => import('./BoardPage.svelte'));
