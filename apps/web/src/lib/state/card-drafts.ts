/**
 * What a new card of a view is made with. Where the view names a default
 * template (`defaultTemplateId`) that is a template of its board, the card
 * starts as the template: its icon, its body and its values; the values the
 * view asks for (its filter's, the column's or group's the card is made in)
 * come over them, and `''`, the group of cards without a value, leaves the
 * template's value of that property out. A template that is gone, or whose
 * body is not to be read, gives nothing.
 */
import type { DocNode } from '../editor/schema.ts';
import { valuesOfCopy } from '../logic/dependencies.ts';
import { isCardTemplate, type BoardView, type PropertyValue } from '../logic/wire.ts';

import type { CardDraft } from './backend.ts';
import type { BoardStore } from './board.svelte.ts';

/** Drops the values `''`: the group of cards without one. */
function withoutEmpty(values: Record<string, PropertyValue>): Record<string, PropertyValue> {
  return Object.fromEntries(Object.entries(values).filter(([, value]) => value !== ''));
}

/** The draft of a new card of `view` with the values it asks for (`properties`). */
export async function newCardDraft(
  board: BoardStore,
  view: BoardView | undefined,
  properties: Record<string, PropertyValue>,
): Promise<CardDraft> {
  const templateId = view?.fields.defaultTemplateId ?? '';
  const template = templateId === '' ? undefined : board.card(templateId);
  const container = board.board;
  if (!template || !isCardTemplate(template) || !container) {
    return { properties: withoutEmpty(properties) };
  }
  let body: DocNode | null;
  try {
    ({ body } = await board.workspace.backend.card(board.boardId, template.id));
  } catch {
    return { properties: withoutEmpty(properties) };
  }
  const onBoard = new Set(board.cards.map((card) => card.id));
  const values = valuesOfCopy(template, container.cardProperties, onBoard);
  return {
    icon: template.fields.icon ?? '',
    body,
    properties: withoutEmpty({ ...values, ...properties }),
  };
}
