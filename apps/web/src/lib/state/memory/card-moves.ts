/**
 * Cards of a board held in memory moved in a view (`moveViewCards`) and set
 * back by an undo (`revertCards`), as the server does both: a move places the
 * cards between their new neighbours and gives them the column's value; a
 * revert gives cards their values and places back, and takes back the next
 * card a completion made, all or none.
 */
import type { Recurrence } from '../../logic/recurrence.ts';
import type { Container } from '../../logic/wire.ts';
import type {
  CardMovesInput,
  CardMovesOutput,
  CardPatch,
  CardRevertInput,
  CardRevertOutput,
} from '../backend.ts';
import { applyCardPatch } from '../patches.ts';

import { blockInBoard, withLastComment } from './block-ops.ts';
import { batchDeleteMemoryCards, requireBoardEditor } from './board-authority.ts';
import { noteCardChanged } from './card-activity.ts';
import { placeAfter, placeCards } from './card-places.ts';
import { makeNextCard, settleCardChange } from './card-recurrence.ts';
import { tellBlocks, type MemoryContainerContext } from './container-ops.ts';
import { fail } from './refuse.ts';
import { summaryOf } from './shapes.ts';
import type { StoredCard } from './world.ts';

export function moveMemoryViewCards(
  ctx: MemoryContainerContext,
  boardId: string,
  viewId: string,
  move: CardMovesInput,
): CardMovesOutput {
  const board = requireBoardEditor(ctx, boardId);
  blockInBoard(ctx.world, boardId, viewId, 'view');
  if (move.cardIds.length === 0 || move.cardIds.length > 200) {
    fail(400, 'cardIds must contain 1..=200 cards', { field: 'cardIds' });
  }
  if (new Set(move.cardIds).size !== move.cardIds.length) {
    fail(400, 'duplicate cardIds', { field: 'cardIds' });
  }
  const movedCards = move.cardIds.map((id) => {
    const block = ctx.world.blocks.get(id) as StoredCard | undefined;
    if (block?.type !== 'card' || block.containerId !== boardId || block.fields.isTemplate) {
      fail(400, 'card is not on this board', { field: 'cardIds' });
    }
    return block;
  });
  const after = move.afterCardId;
  if (after !== undefined && after !== null && after !== '') {
    const card = ctx.world.blocks.get(after) as StoredCard | undefined;
    if (card?.type !== 'card' || card.containerId !== boardId || move.cardIds.includes(card.id)) {
      fail(400, 'invalid afterCardId', { field: 'afterCardId' });
    }
  }
  const made: StoredCard[] = [];
  const grouped = applyMovedGroupProperty(ctx, board, movedCards, move, made);
  let companions: StoredCard[] = [];
  let moved = grouped;
  if (after !== undefined && after !== null) {
    const at = placeAfter(ctx.world, boardId, move.cardIds, after);
    companions = placeCards(ctx.world, boardId, move.cardIds, at, ctx.world.now());
    moved = move.cardIds.flatMap(
      (id) => (ctx.world.blocks.get(id) as StoredCard | undefined) ?? [],
    );
  }
  if (moved.length + companions.length > 0) {
    tellBlocks(ctx.world, boardId, [...moved, ...companions, ...made]);
  }
  const summary = (card: StoredCard) => withLastComment(ctx.world, summaryOf(card));
  return { cards: moved.map(summary), companionCards: companions.map(summary) };
}

/** Gives the moved cards the group's value; the next cards of those it makes done go to `made`. */
function applyMovedGroupProperty(
  ctx: MemoryContainerContext,
  board: Container,
  movedCards: readonly StoredCard[],
  move: CardMovesInput,
  made: StoredCard[],
): StoredCard[] {
  if (!move.groupPropertyId) return [];
  const prop = board.cardProperties.find((p) => p.id === move.groupPropertyId);
  if (!prop) fail(400, 'unknown groupPropertyId', { field: 'groupPropertyId' });
  const groupVal = move.groupValue;
  const cleared =
    groupVal === undefined ||
    groupVal === null ||
    groupVal === '' ||
    (Array.isArray(groupVal) && groupVal.length === 0);
  return movedCards.map((card) =>
    writeCard(
      ctx,
      board,
      card,
      cleared ? { deletedProperties: [prop.id] } : { updatedProperties: { [prop.id]: groupVal } },
      made,
    ),
  );
}

/** Writes `patch` to `card` as a change of it does; the next card it makes goes to `made`. */
function writeCard(
  ctx: MemoryContainerContext,
  board: Container,
  card: StoredCard,
  patch: CardPatch,
  made: StoredCard[],
): StoredCard {
  const changed = applyCardPatch(card, patch);
  const following = settleCardChange(ctx, board, card, changed);
  changed.updatedAt = ctx.world.now();
  changed.modifiedBy = ctx.userId;
  ctx.world.blocks.set(card.id, changed);
  noteCardChanged(ctx.world, card, changed, ctx.userId);
  if (following) made.push(makeNextCard(ctx, board, changed, following));
  return changed;
}

/** What one item of a revert does, as it is found before anything is written. */
interface Planned {
  item: CardRevertInput;
  card: StoredCard;
  /** The next card to take back, where it goes. */
  goes: string | undefined;
  /** How the card repeats again, where it does. */
  repeats: Recurrence | undefined;
}

export function revertMemoryCards(
  ctx: MemoryContainerContext,
  boardId: string,
  items: readonly CardRevertInput[],
): CardRevertOutput {
  const board = requireBoardEditor(ctx, boardId);
  if (items.length === 0 || items.length > 200) {
    fail(400, 'cards must contain 1..=200 cards', { field: 'cards' });
  }
  if (new Set(items.map((item) => item.cardId)).size !== items.length) {
    fail(400, 'duplicate cardId', { field: 'cards' });
  }
  const planned = items.flatMap((item): Planned[] => {
    const card = ctx.world.blocks.get(item.cardId) as StoredCard | undefined;
    if (!card) {
      const trashed = ctx.world.deletedBlocks.get(item.cardId);
      if (trashed?.containerId === boardId) return [];
      fail(400, 'names no card of this board', { field: 'cards' });
    }
    if (card.type !== 'card' || card.containerId !== boardId || card.fields.isTemplate) {
      fail(400, 'names no card of this board', { field: 'cards' });
    }
    const take = item.takeBackNext;
    if (!take) return [{ item, card, goes: undefined, repeats: undefined }];
    if (card.fields.recurredTo !== take.nextId) fail(400, 'names no next card of the card');
    const next = ctx.world.blocks.get(take.nextId) as StoredCard | undefined;
    const live = next?.type === 'card' && next.containerId === boardId && !next.fields.isTemplate;
    if (live && next.fields.recurredTo)
      return [{ item, card, goes: undefined, repeats: undefined }];
    return [{ item, card, goes: live ? next.id : undefined, repeats: take.recurrence }];
  });
  const deletedNextIds: string[] = [];
  const made: StoredCard[] = [];
  const cards = planned.map(({ item, card, goes, repeats }) => {
    if (goes) {
      const next = ctx.world.blocks.get(goes) as StoredCard;
      delete next.fields.recurrence;
      batchDeleteMemoryCards(ctx, boardId, [goes]);
      deletedNextIds.push(goes);
    }
    const changed = writeCard(
      ctx,
      board,
      card,
      {
        ...(item.updatedProperties ? { updatedProperties: item.updatedProperties } : {}),
        ...(item.deletedProperties ? { deletedProperties: [...item.deletedProperties] } : {}),
        ...(repeats ? { recurrence: repeats } : {}),
      },
      made,
    );
    if (item.order !== undefined) {
      const { order: _old, ...fields } = changed.fields;
      changed.fields = item.order ? { ...fields, order: item.order } : fields;
    }
    return changed;
  });
  tellBlocks(ctx.world, boardId, [...cards, ...made]);
  return {
    cards: cards.map((card) => withLastComment(ctx.world, summaryOf(card))),
    deletedNextIds,
  };
}
