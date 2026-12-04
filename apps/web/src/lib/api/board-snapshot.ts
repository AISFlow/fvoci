/**
 * A board as its reader opens it (`getBoardSnapshot`): the board, its views,
 * its cards, its members, what the reader may do there and the people these
 * name, read by the server in one snapshot and answered at once, where they
 * were five reads and a lookup of names.
 */
import type { BoardView, Container } from '../logic/wire.ts';
import type { BoardSnapshot } from '../state/backend.ts';
import { pagesTogether } from '../state/page-reads.ts';

import type { InWorkspaceFn } from './block-requests.ts';
import { cardOf, containerOf, memberOf, userOf, viewOf, type Schemas } from './convert.ts';

/** What reading a board this way keeps for later requests, as its five reads keep it. */
export interface SnapshotDeps {
  readonly inWorkspace: InWorkspaceFn;
  /** The workspace of the board, for the paths of its later requests. */
  learnPlaces(boards: readonly Container[]): void;
  /** Each view as read, which later writes of it start from. */
  learnView(view: BoardView): void;
}

/**
 * The board `boardId` as its reader opens it. The snapshot holds the first
 * page of the cards: a full one is followed by the next pages, read as `cards`
 * reads them, so that what is answered is every card.
 */
export async function readBoardSnapshot(
  deps: SnapshotDeps,
  boardId: string,
): Promise<BoardSnapshot> {
  const told = await deps.inWorkspace<Schemas['BoardSnapshot']>('/boards/{boardId}/snapshot', {
    boardId,
  });
  const board = containerOf(told.board);
  deps.learnPlaces([board]);
  const views = told.views.map(viewOf);
  for (const view of views) deps.learnView(view);
  const cards = await pagesTogether((paging) =>
    paging.page === 0
      ? Promise.resolve(told.cards)
      : deps.inWorkspace<Schemas['Card'][]>(
          '/boards/{boardId}/cards',
          { boardId },
          { query: { ...paging } },
        ),
  );
  return {
    board,
    views,
    cards: cards.map(cardOf),
    members: told.members.map(memberOf),
    permissions: told.permissions,
    users: told.users.map(userOf),
  };
}
