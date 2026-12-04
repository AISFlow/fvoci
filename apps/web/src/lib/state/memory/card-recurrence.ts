/**
 * Cards that repeat for `MemoryBackend`, as the server makes them
 * (`crates/store/src/card_recurrence.rs`): only a board with a rule of done
 * and a due date lets a card repeat (400 `recurrence_needs_board_rules`,
 * but for a copy, which drops it); on a not-done -> done transition:
 * - `spawn_next` (default): completes the card and spawns the next occurrence
 *   card with unchecked tasks, naming it in `recurredTo`.
 * - `advance_due`: advances the same card's due date, resets its done-rule
 *   property to the board's first open state, unchecks body tasks, and keeps
 *   the recurrence chain without creating a new card.
 * - If `until` would be exceeded, the series stops cleanly.
 */
import type { DocNode } from '../../editor/schema.ts';
import { valuesOfCopy } from '../../logic/dependencies.ts';
import { handedOn, isOnChain, nextDueValue } from '../../logic/recurrence-dates.ts';
import {
  anew,
  boardLetsCardsRepeat,
  duePropertyOf,
  isDoneValue,
  modeOf,
  notDoneValue,
  sameRecurrence,
  sameRhythm,
  type Recurrence,
} from '../../logic/recurrence.ts';
import {
  cardProperty,
  cardRecurrence,
  type Container,
  type PropertyValue,
  type StoredDateValue,
} from '../../logic/wire.ts';
import { BackendError, problemOf, refusedMember } from '../backend.ts';

import { settingsOf } from './account.ts';
import { newestBodies, sameBody, writtenWhole } from './body-versions.ts';
import { noteCardMade } from './card-activity.ts';
import { numberBlock } from './card-numbers.ts';
import { placeLast } from './card-places.ts';
import { newStoredBlock, type MemoryContainerContext } from './container-ops.ts';
import { copy } from './shapes.ts';
import type { StoredCard } from './world.ts';

const NEEDS_RULES = 'a card repeats on a board with a rule of done and a due date property';

function refused(): never {
  throw new BackendError(400, {
    ...problemOf(400, NEEDS_RULES),
    reason: 'recurrence_needs_board_rules',
    type: '/problems/recurrence-needs-board-rules',
    errors: [refusedMember('recurrence', NEEDS_RULES)],
  });
}

/** A recurrence on a card of a board that does not let it: refused, or dropped from a copy. */
function refuseOrDrop(card: StoredCard, quiet: boolean): void {
  if (!quiet) refused();
  delete card.fields.recurrence;
}

/** A new card names no next card yet, and repeats only where its board lets it. */
export function settleNewCard(board: Container, card: StoredCard, quiet: boolean): void {
  delete card.fields.recurredTo;
  delete card.fields.recurredToNumber;
  if (card.fields.recurrence && !boardLetsCardsRepeat(board)) refuseOrDrop(card, quiet);
}

/** The next card a change plans: its identifier, which the completed card names already. */
export interface NextCard {
  id: string;
  recurrence: Recurrence;
  nextDue: StoredDateValue | undefined;
  /** The value of the rule's property before the card was done. */
  before?: PropertyValue;
}

/**
 * How a changed card repeats (`sent`), as for the first date of its chain:
 * kept while the rhythm stays the same and `from <= until`; dropped when the
 * rhythm changes, or the due date moves off the chain (`offChain`).
 */
function chained(had: Recurrence | undefined, sent: Recurrence, offChain: boolean): Recurrence {
  if (offChain) return anew(sent);
  if (!had) return sent;
  if (!sameRhythm(had, sent)) return anew(sent);
  const base = anew(sent);
  const keepFrom = had.from && (!base.until || had.from <= base.until) ? had.from : undefined;
  return { ...base, ...(keepFrom ? { from: keepFrom } : {}) };
}

function userTimeZone(ctx: MemoryContainerContext): string {
  const zone = settingsOf(ctx.world, ctx.userId).timeZone;
  return zone === 'auto' ? 'UTC' : zone;
}

/**
 * Whether `after`, `before` as a write changes it, has its due date moved off the
 * chain `before` repeats on, which starts the chain anew: a new due date does,
 * unless it is a date of that chain (the undo of a completion that advanced the
 * card gives a date of the chain back), as the server's `moves_off_chain`.
 */
export function movesOffChain(
  ctx: MemoryContainerContext,
  board: Container,
  before: StoredCard,
  after: StoredCard,
): boolean {
  const due = duePropertyOf(board);
  if (due === undefined) return false;
  const dueAfter = cardProperty(after, due.id);
  if (JSON.stringify(cardProperty(before, due.id)) === JSON.stringify(dueAfter)) return false;
  const had = cardRecurrence(before);
  return !(had !== undefined && isOnChain(had, dueAfter, userTimeZone(ctx)));
}

function advanceInPlace(
  board: Container,
  after: StoredCard,
  recurrence: Recurrence,
  dueId: string,
  nextDue: StoredDateValue,
  timeZone: string,
): void {
  const rule = board.doneWhen;
  const ruled = rule && board.cardProperties.find((prop) => prop.id === rule.propertyId);
  const beforeDue = cardProperty(after, dueId);
  const updated: Record<string, PropertyValue | undefined> = {
    ...after.fields.properties,
    [dueId]: nextDue,
  };
  if (rule && ruled) {
    updated[rule.propertyId] = notDoneValue(ruled, rule, updated[rule.propertyId]);
  }
  after.fields.properties = Object.fromEntries(
    Object.entries(updated).filter(
      (entry): entry is [string, PropertyValue] => entry[1] !== undefined,
    ),
  );
  after.fields.recurrence = handedOn(recurrence, beforeDue, timeZone);
  delete after.fields.recurredTo;
  delete after.fields.recurredToNumber;
  if (after.body) after.body = unchecked(copy(after.body));
}

/**
 * Settles how a changed card repeats before it is stored: handles both
 * `spawn_next` and `advance_due`, and stops cleanly when `until` is exceeded.
 */
export function settleCardChange(
  ctx: MemoryContainerContext,
  board: Container,
  before: StoredCard,
  after: StoredCard,
): NextCard | undefined {
  if (before.fields.recurredTo) after.fields.recurredTo = before.fields.recurredTo;
  else delete after.fields.recurredTo;
  if (before.fields.recurredToNumber !== undefined) {
    after.fields.recurredToNumber = before.fields.recurredToNumber;
  } else delete after.fields.recurredToNumber;
  const sent = cardRecurrence(after);
  if (!sent) return undefined;
  const had = cardRecurrence(before);
  if (!sameRecurrence(had, sent)) {
    if (!boardLetsCardsRepeat(board)) {
      refuseOrDrop(after, false);
      return undefined;
    }
    delete after.fields.recurredTo;
    delete after.fields.recurredToNumber;
  }
  const due = duePropertyOf(board);
  const recurrence = chained(had, sent, movesOffChain(ctx, board, before, after));
  after.fields.recurrence = recurrence;
  const rule = board.doneWhen;
  if (after.fields.isTemplate || !rule || !boardLetsCardsRepeat(board)) return undefined;
  const done = (card: StoredCard): boolean =>
    isDoneValue(rule, cardProperty(card, rule.propertyId));
  if (done(before) || !done(after)) return undefined;
  const timeZone = userTimeZone(ctx);
  const nextDue = due
    ? nextDueValue(recurrence, cardProperty(after, due.id), ctx.world.now(), timeZone)
    : undefined;
  if (due && !nextDue) {
    delete after.fields.recurrence;
    delete after.fields.recurredTo;
    delete after.fields.recurredToNumber;
    return undefined;
  }
  if (modeOf(recurrence) === 'advance_due' && due && nextDue) {
    advanceInPlace(board, after, recurrence, due.id, nextDue, timeZone);
    return undefined;
  }
  const id = ctx.world.newId();
  delete after.fields.recurrence;
  delete after.fields.recurredToNumber;
  after.fields.recurredTo = id;
  return { id, recurrence, nextDue, before: cardProperty(before, rule.propertyId) };
}

/**
 * Gives `card` back the body it had before a completion that advanced it in
 * place unchecked its task items, as the server does
 * (`restore_tasks_before_completion`): the version before the newest, where
 * the newest is the body the card holds and is that one with its task items
 * unchecked; written as a version restored. Whether it was given back.
 */
export function restoreTasksBeforeCompletion(
  ctx: MemoryContainerContext,
  card: StoredCard,
): boolean {
  const held = card.body ?? null;
  const [newest, before] = newestBodies(ctx.world, card.id);
  if (newest === undefined || !before || !sameBody(newest, held) || sameBody(before, held)) {
    return false;
  }
  if (!sameBody(unchecked(before), held)) return false;
  writtenWhole(
    ctx.world,
    card,
    before,
    ctx.userId,
    () => {
      card.body = copy(before);
      card.updatedAt = ctx.world.now();
    },
    'restored',
  );
  ctx.world.bodyWritten?.(card.id);
  return true;
}

function unchecked(node: DocNode): DocNode {
  const attrs = node.type === 'taskItem' ? { ...node.attrs, checked: false } : node.attrs;
  return {
    ...node,
    ...(attrs === undefined ? {} : { attrs }),
    ...(node.content ? { content: node.content.map(unchecked) } : {}),
  };
}

/** Makes the card after `completed`, as `settleCardChange` planned it, by the completer. */
export function makeNextCard(
  ctx: MemoryContainerContext,
  board: Container,
  completed: StoredCard,
  next: NextCard,
): StoredCard {
  const { world } = ctx;
  const timeZone = userTimeZone(ctx);
  const onBoard = new Set(
    world
      .blocksOf(board.id)
      .filter((block) => block.type === 'card')
      .map((card) => card.id),
  );
  const values = valuesOfCopy(completed, board.cardProperties, onBoard);
  /** The values the next card starts with anew: none where it is undefined. */
  const fresh: Record<string, PropertyValue | undefined> = {};
  const rule = board.doneWhen;
  const ruled = rule && board.cardProperties.find((prop) => prop.id === rule.propertyId);
  if (rule && ruled) {
    fresh[rule.propertyId] = notDoneValue(ruled, rule, values[rule.propertyId], next.before);
  }
  const due = duePropertyOf(board);
  if (due) fresh[due.id] = next.nextDue;
  const recurrence = handedOn(next.recurrence, due && values[due.id], timeZone);
  const properties = Object.fromEntries(
    Object.entries({ ...values, ...fresh }).filter(
      (entry): entry is [string, PropertyValue] => entry[1] !== undefined,
    ),
  );
  const block = newStoredBlock(ctx, board.id, completed.parentId, 'card');
  block.id = next.id;
  block.title = completed.title;
  block.fields = {
    icon: completed.fields.icon ?? '',
    isTemplate: false,
    properties,
    recurrence,
  };
  block.body = completed.body ? unchecked(copy(completed.body)) : null;
  numberBlock(world, block);
  placeLast(world, block);
  world.blocks.set(block.id, block);
  noteCardMade(world, block, ctx.userId);
  if (block.number !== undefined) {
    completed.fields = { ...completed.fields, recurredToNumber: block.number };
  }
  return block as StoredCard;
}
