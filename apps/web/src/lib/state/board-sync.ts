/**
 * Live change application, background re-reading, and undo-wrapped mutations
 * for `BoardStore` (`board.svelte.ts`), extracted to keep `BoardStore` concise.
 */
import { ancestorsOf, descendantsOf } from '../logic/card-hierarchy.ts';
import type { BlockPatch, BoardView, Container } from '../logic/wire.ts';

import {
  isBackendError,
  isCardBlock,
  isViewBlock,
  type CardPatch,
  type CardSummary,
  type Change,
} from './backend.ts';
import { handleBoardRefreshFailure, readBoard } from './board-load.ts';
import type { BoardWrites, BlockWrites } from './board-writes.ts';
import type { BoardStore } from './board.svelte.ts';
import type { lastCommentsOf } from './last-comments.ts';
import type { MemberWrites } from './member-writes.ts';
import { authorIds, memberId } from './user-names.ts';
import { reread, take } from './write.ts';

export interface BoardSyncInternals {
  readonly store: BoardStore;
  readonly lastComments: ReturnType<typeof lastCommentsOf>;
  readonly boardWrites: BoardWrites;
  readonly cardWrites: BlockWrites<CardSummary, CardPatch>;
  readonly viewWrites: BlockWrites<BoardView, BlockPatch>;
  readonly people: MemberWrites;
  isInactive(): boolean;
  nextRefresh(): number;
  currentRefresh(): number;
  evictionGen(): number;
  takeBoard(board: Container): void;
  receiveCard(card: CardSummary): void;
  receiveCards(cards: readonly CardSummary[]): void;
  receiveView(view: BoardView): void;
  refreshPermissions(): Promise<void>;
  refresh(): Promise<void>;
}

export function applyBoardChange(internals: BoardSyncInternals, change: Change): void {
  const { store, lastComments, boardWrites, people } = internals;
  switch (change.kind) {
    case 'container':
      if (store.missing) {
        void store.load();
        break;
      }
      if (boardWrites.receive(change.container)) internals.takeBoard(change.container);
      break;
    case 'containerDeleted':
      store.workspace.evictContainer(store.boardId);
      if (store.board?.visibility === 'open' && !store.board.isTemplate && !store.isClosed()) {
        void store.load();
        break;
      }
      store.missing = true;
      store.status = 'failed';
      break;
    case 'members':
      people.told += 1;
      store.members = change.members;
      if (
        store.workspace.me &&
        !change.members.some((member) => member.userId === store.workspace.me?.id)
      ) {
        store.workspace.evictContainer(store.boardId);
      }
      void store.workspace.learnUsers(change.members.map(memberId), { members: true });
      void internals.refreshPermissions();
      break;
    case 'workspaceRole':
      if (change.userId === store.workspace.me?.id) {
        void internals.refreshPermissions();
      }
      break;
    case 'blocks': {
      // The cards of one change at once: a board numbered anew tells of all of them.
      const cards: CardSummary[] = [];
      for (const block of change.blocks) {
        if (isCardBlock(block)) cards.push(block);
        else if (isViewBlock(block)) internals.receiveView(block);
        else {
          if (block.type === 'comment' && block.deletedAt === undefined) {
            lastComments.heard(block);
          }
          store.openCard?.receive(block);
        }
      }
      internals.receiveCards(cards);
      break;
    }
    case 'reactions':
      store.openCard?.receiveReactions(change.blockId, change.reactions);
      break;
    case 'blocksDeleted': {
      const gone = new Set(change.blockIds);
      for (const id of change.blockIds) {
        for (const child of descendantsOf(id, store.hierarchy.childrenMap)) gone.add(child.id);
      }
      const allGone = [...gone];
      lastComments.deleted(allGone);
      store.cards = store.cards.filter((card) => !gone.has(card.id));
      store.views = store.views.filter((view) => !gone.has(view.id));
      store.openCard?.forget(allGone);
      break;
    }
    case 'resync':
      void internals.refresh();
      break;
    default:
      break;
  }
}

export async function refreshBoard(internals: BoardSyncInternals): Promise<void> {
  const { store, lastComments, boardWrites, cardWrites, viewWrites, people } = internals;
  if (store.status !== 'ready' || internals.isInactive()) return;
  const reading = internals.nextRefresh();
  const heard = lastComments.begin();
  const evictionGen = internals.evictionGen();
  const cardsBefore = store.cards.map((card) => card.id);
  const viewsBefore = store.views.map((view) => view.id);
  const membersTold = people.told;
  try {
    const [board, views, cards, members, permissions] = await readBoard(
      store.workspace,
      store.boardId,
    );
    if (reading !== internals.currentRefresh() || internals.isInactive()) return;
    if (boardWrites.receive(board)) internals.takeBoard(board);
    [store.permissions, store.permissionsRole] = [permissions, store.role];
    store.views = reread(store.views, views, viewsBefore, (view) => viewWrites.receive(view));
    const shown = store.cards;
    const read = cards.map((card) => lastComments.settle(card, heard));
    store.cards = reread(shown, read, cardsBefore, (card) => cardWrites.receive(card));
    if (membersTold === people.told) {
      store.members = members;
      void store.workspace.learnUsers(members.map(memberId), { members: true });
    }
    if (internals.evictionGen() === evictionGen) store.evicted = false;
    const open = store.openCard;
    if (open) {
      const card = store.card(open.cardId);
      if (card) open.cardChanged(card);
      else if (cardsBefore.includes(open.cardId)) open.forget([open.cardId]);
      void open.refresh();
    }
  } catch (error) {
    await handleBoardRefreshFailure(
      store,
      error,
      () => reading === internals.currentRefresh() && !internals.isInactive(),
    );
  }
}

export function receiveBoardCard(
  store: BoardStore,
  lastComments: ReturnType<typeof lastCommentsOf>,
  cardWrites: { receive(card: CardSummary): boolean },
  incoming: CardSummary,
): void {
  const card = lastComments.merge(incoming, store.card(incoming.id));
  if (!cardWrites.receive(card)) return;
  void store.workspace.learnUsers(authorIds([card]));
  store.cards = take(store.cards, card);
  store.openCard?.cardChanged(card);
}

/**
 * Takes in the cards of one answer at once, as {@link receiveBoardCard} takes
 * in each: the board's cards change once, however many came (a board numbered
 * anew for a move answers with all of its cards).
 */
export function receiveBoardCards(
  store: BoardStore,
  lastComments: ReturnType<typeof lastCommentsOf>,
  cardWrites: { receive(card: CardSummary): boolean },
  incoming: readonly CardSummary[],
): void {
  const next = [...store.cards];
  const at = new Map(next.map((card, index) => [card.id, index]));
  const taken: CardSummary[] = [];
  for (const one of incoming) {
    const index = at.get(one.id);
    const existing = index === undefined ? undefined : next[index];
    const card = lastComments.merge(one, existing);
    if (!cardWrites.receive(card)) continue;
    if (existing && existing.updatedAt > card.updatedAt) continue;
    if (index === undefined) {
      at.set(card.id, next.length);
      next.push(card);
    } else {
      next[index] = card;
    }
    taken.push(card);
  }
  if (taken.length === 0) return;
  void store.workspace.learnUsers(authorIds(taken));
  store.cards = next;
  for (const card of taken) store.openCard?.cardChanged(card);
}

export async function performBoardAction<T>(
  store: BoardStore,
  redo: () => Promise<T>,
  undo: (value: T) => Promise<void>,
  description: string,
  groupId?: string,
  ready?: () => Promise<void> | undefined,
): Promise<T | undefined> {
  try {
    return await store.workspace.undo.perform(
      () => store.writeJoined(redo),
      undo,
      description,
      groupId,
      false,
      ready,
    );
  } catch (error) {
    if (isBackendError(error) && (error.status === 403 || error.status === 404)) {
      store.workspace.evictContainer(store.boardId);
    }
    store.workspace.report('save', error);
    return undefined;
  }
}

/** Takes back a card the user made, with what is below it; one gone already is gone. */
export async function deleteCardForUndo(store: BoardStore, cardId: string): Promise<void> {
  store.deleting(cardId);
  await goneAlready(store.workspace.backend.batchDeleteCards(store.boardId, [cardId]));
}

/** Takes back a view the user made; one gone already is gone. */
export async function deleteViewForUndo(store: BoardStore, viewId: string): Promise<void> {
  store.deleting(viewId);
  await goneAlready(store.workspace.backend.deleteView(store.boardId, viewId));
}

/** Waits for a deletion, of which a 404 says that it is done already. */
async function goneAlready(deleting: Promise<void>): Promise<void> {
  try {
    await deleting;
  } catch (error) {
    if (!isBackendError(error) || error.status !== 404) throw error;
  }
}

/**
 * Deletes cards, with what is under them, as one step of the history. A card
 * under another one of them goes with that one and is not sent itself: so
 * the server keeps one family, which undo brings back as it was, whichever
 * order the cards came in (one sent first would come back without its parent,
 * at the top). Which cards are under which is read as the deletion is made,
 * once the board takes writes (`writeJoined`), and again when it is redone.
 */
export async function deleteBoardCards(
  store: BoardStore,
  cardIds: readonly string[],
): Promise<void> {
  const chosen = new Set(cardIds);
  if (chosen.size === 0) return;
  await performBoardAction(
    store,
    async () => {
      const { byId } = store.hierarchy;
      const uniqueIds = [...chosen].filter(
        (cardId) => !ancestorsOf(cardId, byId).some((above) => chosen.has(above.id)),
      );
      const gone = new Set<string>();
      for (const cardId of uniqueIds) {
        gone.add(cardId);
        for (const child of descendantsOf(cardId, store.hierarchy.childrenMap)) gone.add(child.id);
      }
      for (const id of gone) store.deleting(id);
      await store.workspace.backend.batchDeleteCards(store.boardId, uniqueIds);
      store.cards = store.cards.filter((card) => !gone.has(card.id));
      if (store.openCard && gone.has(store.openCard.cardId)) store.closeCard();
      return uniqueIds;
    },
    async (deletedIds) => {
      const restored = await store.workspace.backend.batchRestoreCards(store.boardId, deletedIds);
      let next = store.cards;
      for (const card of restored) next = take(next, card);
      store.cards = next;
    },
    'deleteCard',
  );
}
