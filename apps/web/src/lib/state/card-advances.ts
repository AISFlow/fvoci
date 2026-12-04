/**
 * Completions of cards that advance their own due date (`advance_due`): the server sets the
 * same card due on its next date and not done again, and unchecks the task items of its body.
 * Such a completion is sent as the card was read (`readAt`), so that two of one occurrence
 * advance it once; its undo gives the due date before back (none where the card had none) with
 * the value it had before (the server keeps the chain for a date of it), and asks for the body
 * before back where the completion unchecked task items (`restoreTasks`: the server gives it
 * back only while nothing was written in it since); its redo completes the card as the undo
 * left it. A completion of the last occurrence (the next would be past `until`) ends the series
 * instead, in either mode: the server takes the rule away, and the undo gives it back.
 */
import { handedOn, isOnChain, nextDueValue } from '../logic/recurrence-dates.ts';
import {
  anew,
  duePropertyOf,
  isDoneValue,
  sameRecurrence,
  type Recurrence,
} from '../logic/recurrence.ts';
import { isTimeZone } from '../logic/regional.ts';
import {
  cardProperty,
  cardRecurredTo,
  cardRecurrence,
  type Card,
  type Container,
  type PropertyValue,
} from '../logic/wire.ts';

import type { CardPatch, CardRevertInput, CardSummary } from './backend.ts';
import type { BoardStore } from './board.svelte.ts';
import { sameValue } from './inverse-values.ts';
import { applyCardPatch } from './patches.ts';

/** Whether `after`, the change of `before`, completes a card that advances its own due date. */
export function completesAdvancing(
  board: Container | undefined,
  before: Card,
  after: Card,
): boolean {
  const rule = board?.doneWhen;
  if (!rule || cardRecurrence(before)?.mode !== 'advance_due') return false;
  return (
    !isDoneValue(rule, cardProperty(before, rule.propertyId)) &&
    isDoneValue(rule, cardProperty(after, rule.propertyId))
  );
}

/**
 * The `updatedAt` the cards of `cardIds` have once no write of one of them alone is under
 * way, by card: the `readAt` of a write of several cards that completes them.
 */
export async function readNow(
  store: Pick<BoardStore, 'settled' | 'card'>,
  cardIds: readonly string[],
): Promise<Record<string, number>> {
  await store.settled(cardIds);
  const read: Record<string, number> = {};
  for (const cardId of cardIds) {
    const card = store.card(cardId);
    if (card) read[cardId] = card.updatedAt;
  }
  return read;
}

/**
 * Whether the value `value` of `propertyId` completes an occurrence of `card`, which
 * advances its own due date: a done value of the property of the board's rule of done.
 */
export function completesAnOccurrence(
  board: Container | undefined,
  card: Card,
  propertyId: string,
  value: PropertyValue | undefined,
): boolean {
  const rule = board?.doneWhen;
  return (
    rule?.propertyId === propertyId &&
    cardRecurrence(card)?.mode === 'advance_due' &&
    isDoneValue(rule, value)
  );
}

/** The properties `patch` sets or clears. */
export function propertiesOf(patch: CardPatch): string[] {
  return [...Object.keys(patch.updatedProperties ?? {}), ...(patch.deletedProperties ?? [])];
}

/** What a completion that advanced a card in place changed of it: what its undo gives back. */
export interface Advance {
  /** The card's due property. */
  dueId: string;
  /** The due value it had before; undefined for a card that had none. */
  was: PropertyValue | undefined;
  /** Whether the completion unchecked task items that were checked. */
  unchecked: boolean;
}

/** How many task items of `card` are checked, where its summary says. */
const tasksDone = (card: Card): number => (card as Partial<CardSummary>).tasksDone ?? 0;

/**
 * What a change of the properties `changed`, the property of the board's rule of done among
 * them, changed of `before` in advancing it in place: `after` is due otherwise, though the
 * change did not name its due date. Undefined where the card was not advanced.
 */
export function advancedFrom(
  board: Container | undefined,
  before: Card,
  after: Card | undefined,
  changed: readonly string[],
): Advance | undefined {
  const due = board && duePropertyOf(board);
  const rule = board?.doneWhen;
  if (!due || !rule || !after || cardRecurrence(before)?.mode !== 'advance_due') return undefined;
  if (!changed.includes(rule.propertyId) || changed.includes(due.id)) return undefined;
  const was = cardProperty(before, due.id);
  if (sameValue(was, cardProperty(after, due.id))) return undefined;
  return {
    dueId: due.id,
    was: was === undefined ? undefined : structuredClone(was),
    unchecked: tasksDone(before) > 0 && tasksDone(after) === 0,
  };
}

/** A day, in milliseconds. */
const DAY = 86_400_000;

/**
 * When, and in the days of which time zone, the server counts the next date of a completion:
 * now, in the zone of the user's settings, UTC while it follows the device (`auto`) or names
 * none this runtime knows, as the server reads it (`time_zone_of`).
 */
export interface Reckoning {
  readonly now: number;
  readonly timeZone: string;
}

/** The {@link Reckoning} of a completion now, by the user of `settings`. */
export function reckoningOf(settings: { readonly timeZone: string }, now = Date.now()): Reckoning {
  const zone = settings.timeZone;
  return { now, timeZone: zone !== 'auto' && isTimeZone(zone) ? zone : 'UTC' };
}

/**
 * Whether `read` is the card `sent` (a card due `due` that repeats as `rule`) advanced in place
 * by a completion counted as `reckoning` says: due on the date the rule gives next, and on the
 * chain such a completion hands on. A rule counted from the day it is done gives that date by
 * the day of the completion, which may be the day before or after this one (a midnight passed
 * since, the server's clock): those are taken too.
 */
function advancedTo(
  rule: Recurrence,
  due: PropertyValue | undefined,
  read: Card,
  dueId: string,
  { now, timeZone }: Reckoning,
): boolean {
  const handed = handedOn(rule, due, timeZone);
  const repeats = cardRecurrence(read);
  if (!sameRecurrence(repeats, handed) || repeats?.from !== handed.from) return false;
  const shifts = rule.anchor === 'done' ? [0, -DAY, DAY] : [0];
  return shifts.some((shift) =>
    sameValue(nextDueValue(rule, due, now + shift, timeZone), cardProperty(read, dueId)),
  );
}

/**
 * Whether `read`, `before` read again after `patch`, a write whose answer was lost, holds that
 * write as a completion that advanced it in place (`advance_due`), counted as `reckoning` says:
 * the write made the card done; the server sent it anew (another `updatedAt`), not done again;
 * every other value the write names holds; and it is due on the date its rule gives next, on
 * the chain such a completion hands on ({@link advancedTo}). The write was then stored, though
 * the values read are not the ones written.
 *
 * Another client's move of the due date is told apart: the card is due on another date, or it
 * keeps another chain, since a due date moved off its chain starts the chain anew (`from` goes,
 * where an advance hands one on). A move onto exactly the next date of the chain keeps it, and
 * cannot be told from the completion: its values are the ones a completion stored would leave,
 * task items aside.
 */
export function storedAsAdvance(
  board: Container | undefined,
  before: Card | undefined,
  read: Card,
  patch: CardPatch,
  reckoning: Reckoning,
): boolean {
  const rule = board?.doneWhen;
  const due = board && duePropertyOf(board);
  if (!rule || !due || before === undefined || patch.recurrence !== undefined) return false;
  // As the write leaves the card before the server settles it: a due date it names is the
  // one the completion counts from, and starts the chain anew where it is off it.
  const sent = applyCardPatch(before, patch);
  const repeats = cardRecurrence(sent);
  if (repeats?.mode !== 'advance_due' || read.updatedAt === before.updatedAt) return false;
  if (!isDoneValue(rule, patch.updatedProperties?.[rule.propertyId])) return false;
  if (isDoneValue(rule, cardProperty(read, rule.propertyId))) return false;
  const named = propertiesOf(patch);
  const others = named.filter((id) => id !== rule.propertyId && id !== due.id);
  if (!others.every((id) => sameValue(cardProperty(read, id), cardProperty(sent, id)))) {
    return false;
  }
  const dueSent = cardProperty(sent, due.id);
  const moved = named.includes(due.id) && !isOnChain(repeats, dueSent, reckoning.timeZone);
  return advancedTo(moved ? anew(repeats) : repeats, dueSent, read, due.id, reckoning);
}

/**
 * The rule a change of the properties `changed` took away from `before` by completing its last
 * occurrence: `after` is done, repeats no more and made no next card. Undefined otherwise.
 */
export function endedBy(
  board: Container | undefined,
  before: Card,
  after: Card | undefined,
  changed: readonly string[],
): Recurrence | undefined {
  const rule = board?.doneWhen;
  const recurrence = cardRecurrence(before);
  if (!rule || !recurrence || !after || cardRecurrence(after)) return undefined;
  if (!changed.includes(rule.propertyId)) return undefined;
  const done = (card: Card): boolean => isDoneValue(rule, cardProperty(card, rule.propertyId));
  if (done(before) || !done(after) || cardRecurredTo(after) !== cardRecurredTo(before)) {
    return undefined;
  }
  return structuredClone(recurrence);
}

/** Values set back (and cleared) by the undo of a change. */
type ValuesBack = Pick<CardRevertInput, 'updatedProperties' | 'deletedProperties'>;

/** The values the undo of a completion sets back (`values`), with the due value `advance` took. */
export function withDueBack(values: ValuesBack, advance: Advance | undefined): ValuesBack {
  if (!advance) return values;
  const { dueId, was } = advance;
  const updated = Object.entries(values.updatedProperties ?? {}).filter(([id]) => id !== dueId);
  const deleted = (values.deletedProperties ?? []).filter((id) => id !== dueId);
  if (was === undefined) deleted.push(dueId);
  else updated.push([dueId, was]);
  return {
    ...(updated.length > 0 ? { updatedProperties: Object.fromEntries(updated) } : {}),
    ...(deleted.length > 0 ? { deletedProperties: deleted } : {}),
  };
}

/**
 * The item of `revertCards` that sets `cardId` back from a completion: its values before
 * (`values`), the due value it was advanced from and the body before it (`advance`), and the
 * rule its last occurrence took away (`ended`).
 */
export function completionReverted(
  cardId: string,
  values: ValuesBack,
  advance: Advance | undefined,
  ended: Recurrence | undefined,
): CardRevertInput {
  return {
    cardId,
    ...withDueBack(values, advance),
    ...(ended ? { recurrence: ended } : {}),
    ...(advance?.unchecked ? { restoreTasks: true } : {}),
  };
}

/**
 * Notes in `advanced` what the change of `changed` advanced of the cards of `before`, as the
 * board shows them now (`now`), and in `ended` the rules it took away from those whose series
 * it ended.
 */
export function noteAdvances(
  board: Container | undefined,
  before: ReadonlyMap<string, Card | undefined>,
  now: (cardId: string) => Card | undefined,
  changed: readonly string[],
  advanced: Map<string, Advance>,
  ended: Map<string, Recurrence>,
): void {
  advanced.clear();
  ended.clear();
  for (const [cardId, card] of before) {
    if (!card) continue;
    const advance = advancedFrom(board, card, now(cardId), changed);
    if (advance) advanced.set(cardId, advance);
    const rule = endedBy(board, card, now(cardId), changed);
    if (rule) ended.set(cardId, rule);
  }
}
