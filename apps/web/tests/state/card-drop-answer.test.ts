/**
 * A drop that numbers the board anew is answered with every card it
 * renumbered, and the change is told of all of them: the board's cards are
 * set once for what the drop shows at once, once for the answer and once for
 * the change told, however many cards each names (each set copies them all).
 */
import { describe, expect, it, vi } from 'vitest';

import { cardPlace } from '$lib/logic/wire.ts';
import type { SeedTemplate } from '$lib/state/memory/seed.ts';

import { openFirstBoard, setup, SMALL, STATUS } from './support.ts';

/** SMALL with its three cards at the same place: a card dropped between two of them numbers the board. */
const TIED: SeedTemplate = {
  ...SMALL,
  key: 'tied',
  cards: SMALL.cards.map((card) => ({
    ...card,
    fields: { ...card.fields, order: 'V', properties: { [STATUS]: 'todo' } },
  })),
};

describe('a drop that numbers the board anew', () => {
  it('sets the board’s cards once at the drop, the answer and the change told, and is undone', async () => {
    const { board, workspace } = await openFirstBoard(setup([TIED]));
    const view = board.views[0];
    const [first, second, third] = [...board.realCards].sort((a, b) => (a.id < b.id ? -1 : 1));
    if (!view || !first || !second || !third) throw new Error('missing view or cards');
    const set = vi.spyOn(board, 'cards', 'set');

    await board.dropCards({ viewId: view.id, cardIds: [third.id], optionId: 'todo', index: 1 });
    expect(set).toHaveBeenCalledTimes(3);
    const place = (id: string): string => cardPlace(board.card(id) ?? first) ?? '';
    expect(place(first.id) < place(third.id)).toBe(true);
    expect(place(third.id) < place(second.id)).toBe(true);

    await workspace.undoLast();
    for (const card of [first, second, third]) expect(place(card.id)).toBe('V');
    set.mockRestore();
  });
});
