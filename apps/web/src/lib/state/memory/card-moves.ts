/**
 * Cards of a board held in memory moved in a view (`moveViewCards`) and set
 * back by an undo (`revertCards`), as the server does both: a move places the
 * cards between their new neighbours and gives them the column's value; a
 * revert gives cards their values and places back, and takes back the next
 * card a completion made, all or none.
 */
import {
  anew,
  boardLetsCardsRepeat,
  isDoneValue,
  type Recurrence,
} from '../../logic/recurrence.ts';
import { cardProperty, cardRecurrence, type Container } from '../../logic/wire.ts';
import type {
  CardMovesInput,
  CardMovesOutput,
  CardPatch,
  CardRevertInput,
  CardRevertOutput,
  CardSummary,
} from '../backend.ts';
import { applyCardPatch } from '../patches.ts';

import { blockInBoard, withLastComments } from './block-ops.ts';
import { batchDeleteMemoryCards, requireBoardEditor } from './board-authority.ts';
import { noteCardChanged } from './card-activity.ts';
import { placeAfter, placeCards } from './card-places.ts';
import { keptAround } from './body-versions.ts';
import {
  makeNextCard,
  movesOffChain,
  restoreTasksBeforeCompletion,
  settleCardChange,
} from './card-recurrence.ts';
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
  checkMovesRead(movedCards, move);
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
  return { cards: summariesOf(ctx, moved), companionCards: summariesOf(ctx, companions) };
}

const summariesOf = (ctx: MemoryContainerContext, cards: readonly StoredCard[]): CardSummary[] =>
  withLastComments(
    ctx.world,
    cards.map((card) => summaryOf(card)),
  );

/**
 * Refuses a `readAt` of a card the move does not name (400), and, where the move gives
 * the cards the group's value, a card named in it that changed since (409).
 */
function checkMovesRead(movedCards: readonly StoredCard[], move: CardMovesInput): void {
  for (const [cardId, readAt] of Object.entries(move.readAt ?? {})) {
    const card = movedCards.find((one) => one.id === cardId);
    if (!card) fail(400, 'readAt names a card the move does not', { field: 'readAt' });
    if (move.groupPropertyId && card.updatedAt !== readAt) {
      fail(409, 'the card changed since it was read');
    }
  }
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
  keptAround(ctx.world, card, changed, ctx.userId);
  noteCardChanged(ctx.world, card, changed, ctx.userId);
  if (following) made.push(makeNextCard(ctx, board, changed, following));
  return changed;
}

/**
 * Whether `patch` makes done `card`, which advances its own due date (`advance_due`, as it has
 * it or as the patch gives it back), on a board whose cards repeat: as the server's
 * `completes_in_place`, a set back of a state it was in, not a completion.
 */
function completesInPlace(board: Container, card: StoredCard, patch: CardPatch): boolean {
  const rule = board.doneWhen;
  if (!rule || !boardLetsCardsRepeat(board)) return false;
  const after = applyCardPatch(card, patch);
  const done = (one: StoredCard): boolean => isDoneValue(rule, cardProperty(one, rule.propertyId));
  return cardRecurrence(after)?.mode === 'advance_due' && !done(card) && done(after);
}

/**
 * Writes `patch` back on `card`. One that makes done a card that advances its own due date is
 * written without its rule, which then goes back as it was given or kept, its chain anew where
 * the patch moves the due date off it: its due date and body stay as they are (the server's
 * `write_back`).
 */
function writeBack(
  ctx: MemoryContainerContext,
  board: Container,
  card: StoredCard,
  patch: CardPatch,
  made: StoredCard[],
): StoredCard {
  if (!completesInPlace(board, card, patch)) return writeCard(ctx, board, card, patch, made);
  const after = applyCardPatch(card, patch);
  const given = cardRecurrence(after);
  const rule = given && movesOffChain(ctx, board, card, after) ? anew(given) : given;
  const changed = writeCard(ctx, board, card, { ...patch, recurrence: null }, made);
  if (rule) changed.fields.recurrence = structuredClone(rule);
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
    if (take && item.recurrence) {
      fail(400, 'a card that takes its next card back repeats as takeBackNext says', {
        field: 'cards',
      });
    }
    if (!take) return [{ item, card, goes: undefined, repeats: item.recurrence }];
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
    const changed = writeBack(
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
  // The bodies come back once the values are back, as the server writes them after.
  const tasksNotRestored = planned
    .filter(({ item }) => item.restoreTasks)
    .map(({ item }) => item.cardId)
    .filter((cardId) => {
      const card = cards.find((one) => one.id === cardId);
      return !card || !restoreTasksBeforeCompletion(ctx, card);
    });
  tellBlocks(ctx.world, boardId, [...cards, ...made]);
  return {
    cards: summariesOf(ctx, cards),
    deletedNextIds,
    tasksNotRestored,
  };
}
