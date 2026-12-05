/**
 * What a board's admin is told when a change of its intake forms is refused:
 * that public links are off (for the organization or the server), which a form
 * that takes responses needs; where the settings were refused, named by
 * `placeOf` from the JSON Pointers the server answers with; or that the change
 * was not saved.
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import { isBackendError } from '$lib/state/backend.ts';

export function formProblem(error: unknown, placeOf?: (pointer: string) => string): string {
  if (!isBackendError(error)) return m.boardform_failed();
  if (error.reason === 'public_links_off' || error.reason === 'sharing_disabled') {
    return m.boardform_public_off();
  }
  const places = new Set<string>();
  for (const entry of error.errors) {
    const place = entry.pointer && placeOf?.(entry.pointer);
    if (place) places.add(place);
  }
  return places.size > 0
    ? m.boardform_refused_at({ places: [...places].join(', ') })
    : m.boardform_failed();
}
