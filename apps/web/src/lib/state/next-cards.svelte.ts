/**
 * The next cards that completing cards that repeat makes (`logic/recurrence.ts`):
 * which next card a change made, what its undo sends to take that card back
 * (`revertCards`: the next card goes and the completed card repeats again; a
 * next card done already stays, and the chain goes on from it), and the
 * notice that tells the one who made it, with its number, with a way to undo it.
 * The same notice tells the one who undid completions that advanced cards in
 * place that the task items of some stay unchecked: their bodies were written
 * since.
 */
import type { Recurrence } from '../logic/recurrence.ts';
import { cardRecurredTo, cardRecurredToNumber, cardRecurrence, type Card } from '../logic/wire.ts';

import type { BoardStore } from './board.svelte.ts';
import type { Workspace } from './workspace.svelte.ts';

/** A next card a change made: what the undo of the change takes back. */
export interface MadeNext {
  nextId: string;
  /** How the completed card repeated: its undo hands it back. */
  recurrence: Recurrence;
  /** The number the server gave the next card, as the completed card names it. */
  number: number | undefined;
}

/** The next card that `after` names and `before`, which repeated, did not: the change made it. */
export function nextMadeBy(
  before: Card | undefined,
  after: Card | undefined,
): MadeNext | undefined {
  if (!before || !after) return undefined;
  const nextId = cardRecurredTo(after);
  const recurrence = cardRecurrence(before);
  if (!nextId || !recurrence || nextId === cardRecurredTo(before)) return undefined;
  return { nextId, recurrence, number: cardRecurredToNumber(after) };
}

/** Notes in `made` the next cards the cards of `before`, as the board shows them now, name since: by the card completed. */
export function noteNextCards(
  store: BoardStore,
  before: ReadonlyMap<string, Card | undefined>,
  made: Map<string, MadeNext>,
): void {
  made.clear();
  for (const [cardId, card] of before) {
    const next = nextMadeBy(card, store.card(cardId));
    if (next) made.set(cardId, next);
  }
}

export interface NextCardNotice {
  /** Tells one notice from the next. */
  id: number;
  /** Of next cards made (`made`, with a way to undo the change), or of task items left unchecked by an undo (`tasksKept`). */
  kind: 'made' | 'tasksKept';
  /** The number of the next card on its board; unknown when it could not be read. */
  number: number | undefined;
  /** How many next cards the change made: more than one when several cards were moved at once. */
  count: number;
  /** The step of the change in the history of undo (`UndoManager.currentStep`). */
  step: number;
}

/** How long a notice is shown. */
export const NOTICE_MS = 8000;

let noticeCounter = 0;

/** The notice of the next cards a person's change made, one at a time, for a workspace; it goes after `NOTICE_MS`. */
export class NextCardNotices {
  notice = $state.raw<NextCardNotice | undefined>(undefined);
  readonly #workspace: Workspace;

  constructor(workspace: Workspace) {
    this.#workspace = workspace;
  }

  /** Says that the change at `step` made `made` on the board of `store`. */
  say(made: readonly MadeNext[], step: number): void {
    const first = made[0];
    if (!first) return;
    // The completed card names the next card's number: nothing more is read.
    const { number } = first;
    this.#show({ kind: 'made', number, count: made.length, step });
  }

  /** Says that the undo of completions left the task items of `count` cards unchecked: their bodies were written since. */
  sayTasksKept(count: number): void {
    if (count < 1) return;
    this.#show({ kind: 'tasksKept', number: undefined, count, step: -1 });
  }

  #show(notice: Omit<NextCardNotice, 'id'>): void {
    noticeCounter += 1;
    const id = noticeCounter;
    this.notice = { id, ...notice };
    setTimeout(() => {
      this.dismiss(id);
    }, NOTICE_MS);
  }

  dismiss(id: number): void {
    if (this.notice?.id === id) this.notice = undefined;
  }

  /**
   * Undoes the change the notice is of, while it is the change to undo; after
   * a later one it only goes (that change is undone first, as undo always does).
   */
  async undo(): Promise<void> {
    const notice = this.notice;
    if (notice?.kind !== 'made') return;
    this.notice = undefined;
    const undo = this.#workspace.undo;
    if (undo.canUndo && undo.currentStep === notice.step) {
      await this.#workspace.undoLast();
    }
  }
}

const notices = new WeakMap<Workspace, NextCardNotices>();

/** The notices of next cards of a workspace. */
export function nextCardNotices(workspace: Workspace): NextCardNotices {
  let found = notices.get(workspace);
  if (!found) {
    found = new NextCardNotices(workspace);
    notices.set(workspace, found);
  }
  return found;
}
