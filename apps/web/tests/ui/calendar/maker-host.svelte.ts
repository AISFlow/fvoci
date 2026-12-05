/** Instantiates `CardMaker` inside `$effect.root` for headless Vitest tests. */
import { CardMaker } from '$lib/features/views/calendar/making.svelte.ts';
import type { CalendarDate } from '$lib/logic/dates.ts';
import type { BoardView, PropertyTemplate } from '$lib/logic/wire.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';

export function mountCardMaker(
  context: () => {
    board: BoardStore;
    view: BoardView;
    templates: readonly PropertyTemplate[];
    template: PropertyTemplate | undefined;
  },
  hooks: {
    select: (date: CalendarDate) => void;
    focusDay: () => void;
    onOpenCard: (cardId: string) => void;
  },
): { maker: CardMaker; destroy: () => void } {
  let maker!: CardMaker;
  const destroy = $effect.root(() => {
    maker = new CardMaker(context, hooks);
  });
  return { maker, destroy };
}
