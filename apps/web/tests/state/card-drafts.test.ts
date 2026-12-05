/**
 * A new card of a view that names a default template starts as the template:
 * its icon, its body and its values, under the values the view asks for.
 */
import { describe, expect, it } from 'vitest';

import { cardProperty } from '$lib/logic/wire.ts';
import { newCardDraft } from '$lib/state/card-drafts.ts';
import type { SeedTemplate } from '$lib/state/memory/seed-templates.ts';

import { OWNER, SMALL, STATUS, openFirstBoard, setup, text } from './support.ts';

/** SMALL with a card template, `t`, that its view makes new cards from. */
function withTemplate(defaultTemplateId: string): SeedTemplate {
  const [view] = SMALL.views;
  if (!view) throw new Error('SMALL has a view');
  return {
    ...SMALL,
    views: [{ ...view, fields: { ...view.fields, defaultTemplateId } }],
    cards: [
      ...SMALL.cards,
      {
        id: 't',
        title: 'Bug report',
        fields: {
          icon: '🐞',
          isTemplate: true,
          properties: { [STATUS]: 'doing', [OWNER]: 'nobody' },
        },
        body: text('steps to reproduce'),
      },
    ],
  };
}

describe('a new card of a view', () => {
  it('starts as the default template, under the values the view asks for', async () => {
    const { board } = await openFirstBoard(setup([withTemplate('t')]));
    const view = board.orderedViews[0];
    const draft = await newCardDraft(board, view, { [STATUS]: 'todo' });
    expect(draft.icon).toBe('🐞');
    expect(draft.body).toEqual(text('steps to reproduce'));
    const template = board.cards.find((card) => card.fields.isTemplate);
    expect(draft.properties).toEqual({
      [STATUS]: 'todo',
      [OWNER]: template && cardProperty(template, OWNER),
    });
    // Made in the group of cards without a status: the template's is left out.
    const plain = await newCardDraft(board, view, { [STATUS]: '' });
    expect(plain.properties?.[STATUS]).toBeUndefined();
    const card = await board.createCard(draft);
    expect(card?.fields.icon).toBe('🐞');
    expect(card?.fields.isTemplate).toBe(false);
  });

  it('is plain where the view names no template, or one that is not there', async () => {
    for (const named of ['', 'c1', 'gone']) {
      const { board } = await openFirstBoard(setup([withTemplate(named)]));
      const draft = await newCardDraft(board, board.orderedViews[0], { [STATUS]: 'todo', x: '' });
      expect(draft).toEqual({ properties: { [STATUS]: 'todo' } });
    }
  });
});
