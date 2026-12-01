/**
 * The places of the cards of a board held in memory, as the server gives
 * them (`logic/card-places.ts`): a new card that is no template goes last,
 * and cards placed among others take places between their new neighbours.
 */
import { placeCardsAt, type PlacedCard } from '../../logic/card-places.ts';
import { orderBetween } from '../../logic/page-order.ts';
import { manualComparator } from '../../logic/sort.ts';

import type { StoredBlock, StoredCard } from './world.ts';
import type { World } from './world.ts';

/** The cards of the board that are no templates, in its manual order. */
export function ordinaryCardsOf(world: World, boardId: string): StoredCard[] {
  return world
    .blocksOf(boardId)
    .filter((block): block is StoredCard => block.type === 'card' && !block.fields.isTemplate)
    .sort(manualComparator);
}

/** Gives `block`, a new card, the last place of its board; a template has none. */
export function placeLast(world: World, block: StoredBlock): void {
  if (block.type !== 'card' || block.fields.isTemplate) return;
  const last = ordinaryCardsOf(world, block.containerId)
    .filter((card) => card.id !== block.id)
    .map((card) => card.fields.order)
    .filter((order): order is string => typeof order === 'string' && order !== '')
    .reduce<string | undefined>(
      (most, order) => (most === undefined || order > most ? order : most),
      undefined,
    );
  block.fields = { ...block.fields, order: orderBetween(last, undefined) };
}

/**
 * Places the cards of `movedIds`, in that order, at `at` among the board's
 * other cards, and returns the others numbered anew to leave them room.
 */
export function placeCards(
  world: World,
  boardId: string,
  movedIds: readonly string[],
  at: number,
  now: number,
): StoredCard[] {
  const moving = new Set(movedIds);
  const others = ordinaryCardsOf(world, boardId).filter((card) => !moving.has(card.id));
  const placed: PlacedCard[] = others.map((card) => ({
    id: card.id,
    order: card.fields.order || undefined,
    createdAt: card.createdAt,
  }));
  const placing = placeCardsAt(placed, at, movedIds.length);
  const write = (id: string, order: string): StoredCard | undefined => {
    const card = world.blocks.get(id) as StoredCard | undefined;
    if (!card) return undefined;
    card.fields = { ...card.fields, order };
    card.updatedAt = now;
    return card;
  };
  movedIds.forEach((id, index) => write(id, placing.orders[index] ?? ''));
  return placing.renumbered.flatMap(([id, order]) => write(id, order) ?? []);
}

/** The place among the board's other cards right after `afterCardId` (`''` for the first). */
export function placeAfter(
  world: World,
  boardId: string,
  movedIds: readonly string[],
  afterCardId: string,
): number {
  if (afterCardId === '') return 0;
  const moving = new Set(movedIds);
  const others = ordinaryCardsOf(world, boardId).filter((card) => !moving.has(card.id));
  return others.findIndex((card) => card.id === afterCardId) + 1;
}
