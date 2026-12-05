/**
 * The items of a letter added to a board as cards: the board given the R&R
 * properties it lacks first (where the reader may change its properties),
 * then a card for each item, its code, source, severity and a stage of
 * "not started", and a body with the comment quoted and two sections to
 * write (body.ts), in the board's language. All the cards are one step of
 * the history (`materializeRnrCards`).
 */
import type { DocNode } from '$lib/editor/schema.ts';
import { getLocale } from '$lib/i18n/paraglide/runtime.js';
import {
  optionFor,
  rnrProperties,
  severityOfLabel,
  sourceOfLabel,
  stageOfLabel,
} from '$lib/logic/rnr-schema.ts';
import type { PropertyTemplate } from '$lib/logic/wire.ts';
import type { CardDraft } from '$lib/state/backend.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';
import { ensureRnrProperties, materializeRnrCards, RNR_BATCH_LIMIT } from '$lib/state/rnr-board.ts';

import { HEADINGS_EN, HEADINGS_KO, itemBody, type BodyHeadings } from './body.ts';
import type { RnrItem } from './model.ts';

export { RNR_BATCH_LIMIT };

/** The headings of a body written in the reader's language. */
export const bodyHeadings = (): BodyHeadings => (getLocale() === 'ko' ? HEADINGS_KO : HEADINGS_EN);

/** The card of an item on a board with `properties`. */
export function cardDraftOf(
  item: RnrItem,
  properties: readonly PropertyTemplate[],
  headings: BodyHeadings,
): CardDraft {
  const found = rnrProperties(properties);
  const values: Record<string, string> = {};
  const set = (property: PropertyTemplate | undefined, value: string | undefined): void => {
    if (property && value) values[property.id] = value;
  };
  set(found.code, item.code);
  set(found.source, optionFor(found.source, item.source, sourceOfLabel));
  set(found.severity, optionFor(found.severity, item.severity, severityOfLabel));
  set(found.status, optionFor(found.status, 'todo', stageOfLabel));
  const body: DocNode = itemBody(item.comment, headings);
  return { title: item.title.trim() || item.code, properties: values, body };
}

export type Materialized =
  | { ok: true; count: number }
  | { ok: false; problem: 'read-only' | 'no-schema' | 'too-many' | 'failed' };

/** Adds the items to the board as cards. */
export async function materialize(
  board: BoardStore,
  items: readonly RnrItem[],
): Promise<Materialized> {
  if (!board.canEdit) return { ok: false, problem: 'read-only' };
  if (items.length > RNR_BATCH_LIMIT) return { ok: false, problem: 'too-many' };
  const properties = await ensureRnrProperties(
    board,
    items.map((item) => item.source),
  );
  const found = rnrProperties(properties);
  // Each item's source and severity has to be an option to set: a card without them is no item.
  const storable = (item: RnrItem): boolean =>
    optionFor(found.source, item.source, sourceOfLabel) !== undefined &&
    optionFor(found.severity, item.severity, severityOfLabel) !== undefined;
  if (!found.code || !items.every(storable)) return { ok: false, problem: 'no-schema' };
  const headings = bodyHeadings();
  const drafts = items.map((item) => cardDraftOf(item, properties, headings));
  const count = await materializeRnrCards(board, drafts);
  return count > 0 ? { ok: true, count } : { ok: false, problem: 'failed' };
}
