/**
 * The account's hub of today (`/today`): what `backend.accountToday()` reads
 * across the open spaces, and a line for each diary of the reader's own
 * space, its days in a row reckoned here from the days it has written
 * (`backend.diary.runs`): the server never picks the day. Done is given to a
 * card from here by its board's rule (`doneWhen`), one chosen here where the
 * board has none, and a unit due is put off by days.
 */
import { SvelteSet } from 'svelte/reactivity';

import { addDays, dateOfInstant, type CalendarDate } from '../logic/dates.ts';
import { streakOf } from '../logic/diary-streak.ts';
import { doneValue } from '../logic/done-rule.ts';
import type { Container, DoneRule } from '../logic/wire.ts';

import { isBackendError, isOwnSpace, type AccountToday } from './backend.ts';
import type { TodayCardItem, TodayUnitEntry } from './authority-types.ts';
import type { DiaryRun } from './diary-types.ts';
import { isOpen } from './workspace-entry.ts';
import type { LoadStatus, Workspace } from './workspace.svelte.ts';

/** A diary of the reader's own space, as today finds it. */
export interface TodayDiary {
  workspaceId: string;
  diaryId: string;
  title: string;
  /** Days written in a row up to today, or up to yesterday while today is not written yet. */
  streak: number;
  writtenToday: boolean;
}

/** A board of the cards due, read for its rule of done, with what the reader may do on it. */
export interface TodayBoard {
  board: Container;
  /** A card of it may be made done. */
  canEdit: boolean;
  /** Its rule of done may be chosen. */
  canChooseDone: boolean;
}

/**
 * Whether the rule of done of `board` gives a card a value: a box ticked, or the first
 * option it names, of a property the board still has.
 */
function givesDone(board: Container): boolean {
  const rule = board.doneWhen;
  if (!rule || !board.cardProperties.some((prop) => prop.id === rule.propertyId)) return false;
  return rule.kind === 'checkbox' || rule.optionIds.length > 0;
}

/** Whether `runs` have `today` among their days. */
function writtenOn(runs: readonly DiaryRun[], today: CalendarDate): boolean {
  return runs.some((run) => run.from <= today && today <= run.to);
}

const NO_DIARIES: readonly TodayDiary[] = [];

export class TodayHubStore {
  readonly workspace: Workspace;
  status = $state<LoadStatus>('idle');
  data = $state.raw<AccountToday | undefined>(undefined);
  #diaries = $state.raw<readonly TodayDiary[]>(NO_DIARIES);
  readonly #hasOpenOwn = $derived.by(() =>
    this.workspace.workspaces.some((ws) => isOwnSpace(ws) && isOpen(ws)),
  );
  /** The boards of the cards due, as read for their rules of done. */
  boards = $state.raw<readonly TodayBoard[]>([]);
  /** The diaries of the reader's own space; empty immediately whenever no own space is open. */
  readonly diaries = $derived.by<readonly TodayDiary[]>(() =>
    this.#hasOpenOwn ? this.#diaries : NO_DIARIES,
  );

  #readings = 0;
  /**
   * The units being completed or put off from here, whose save is on its way: left off
   * every read meanwhile, as a read that answers before the save may still list them.
   */
  readonly #unitsActedOn = new SvelteSet<string>();
  #diaryReadings = 0;
  #diariesRead = false;
  #diaryPending: Promise<void> | undefined;
  #closed = false;
  /** The cards whose completion is on its way: one completion each at a time. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- nothing that is drawn reads it
  #marking = new Set<string>();
  readonly #stop: () => void;

  constructor(workspace: Workspace) {
    this.workspace = workspace;
    this.#stop = workspace.backend.watchSelf((change) => {
      if (this.#closed) return;
      // A notification changes what is due, not what the diaries have written.
      if (change.kind === 'resync') void this.load();
      else if (change.kind === 'notifications') void this.load({ diaries: false });
    });
  }

  /** Read after an answer comes: the store may have closed meanwhile. */
  #isClosed(): boolean {
    return this.#closed;
  }

  /** The page it was made for has gone (or read another account's today). */
  get closed(): boolean {
    return this.#closed;
  }

  /**
   * Reads diaries when asked (`force`), or waits on / starts the initial diary read so an early
   * `load({ diaries: false })` never discards an in-flight diary fetch or flashes empty `[]`.
   */
  #ensureDiaries(force: boolean): Promise<void> {
    if (!this.#hasOpenOwn && this.#diariesRead) {
      this.#diaries = NO_DIARIES;
      this.#diariesRead = false;
    }
    if (force || (!this.#diariesRead && !this.#diaryPending)) {
      const diaryGen = ++this.#diaryReadings;
      const run: Promise<void> = this.#readDiaries()
        .then((result) => {
          if (this.#isClosed() || diaryGen !== this.#diaryReadings) return;
          if (result.kind === 'ok') {
            this.#diaries = result.diaries;
            this.#diariesRead = true;
          } else if (result.kind === 'refused') {
            this.#diaries = NO_DIARIES;
            this.#diariesRead = false;
            this.workspace.ends(result.error, true);
          }
        })
        .finally(() => {
          if (this.#diaryPending === run) this.#diaryPending = undefined;
        });
      this.#diaryPending = run;
      return run;
    }
    if (!this.#diariesRead && this.#diaryPending) return this.#diaryPending;
    return Promise.resolve();
  }

  /** Reads it all again; the diaries' days too unless `diaries` is false. */
  async load({ diaries: withDiaries = true }: { diaries?: boolean } = {}): Promise<void> {
    if (this.#isClosed()) return;
    this.#readings += 1;
    const reading = this.#readings;
    if (!this.data) this.status = 'loading';
    try {
      const [today] = await Promise.all([
        this.workspace.backend.accountToday(),
        this.#ensureDiaries(withDiaries),
      ]);
      if (this.#isClosed() || reading !== this.#readings) return;
      this.data = this.#withoutActedOn(today);
      this.status = 'ready';
      void this.#readBoards(today.cards, reading);
    } catch (error) {
      if (this.#isClosed() || reading !== this.#readings) return;
      this.status = 'failed';
      this.workspace.report('load', error);
    }
  }

  /** The board of `boardId`, once read. */
  board(boardId: string): TodayBoard | undefined {
    return this.boards.find((one) => one.board.id === boardId);
  }

  /** Whether a card of `boardId` can be made done from here: its board's rule gives a value, and the reader may write. */
  canMarkDone(boardId: string): boolean {
    const read = this.board(boardId);
    return read !== undefined && read.canEdit && givesDone(read.board);
  }

  /**
   * Gives `card` the value its board's rule calls done, and leaves it off the list. A read
   * on its way, which may have it still, is dropped, and what is due is read again after.
   * A card that advances its own due date is completed as it was read (`readAt`), so that a
   * second completion of the same occurrence, from here again or from elsewhere, is refused
   * rather than advancing it a second step; while one completion of a card is on its way,
   * another of it from here does nothing.
   */
  async markDone(card: TodayCardItem): Promise<void> {
    const board = this.board(card.boardId)?.board;
    const rule = board?.doneWhen;
    if (!board || !rule || !this.canMarkDone(card.boardId)) return;
    if (this.#marking.has(card.cardId)) return;
    this.#marking.add(card.cardId);
    const backend = this.workspace.backend;
    const property = board.cardProperties.find((prop) => prop.id === rule.propertyId);
    this.#leave((data) => ({
      ...data,
      cards: data.cards.filter((one) => one.cardId !== card.cardId),
    }));
    try {
      const had =
        property?.type === 'multiSelect'
          ? (await backend.card(card.boardId, card.cardId)).fields.properties[rule.propertyId]
          : undefined;
      const value = doneValue(rule, property, had);
      if (value !== undefined) {
        await backend.patchCard(card.boardId, card.cardId, {
          updatedProperties: { [rule.propertyId]: value },
          ...(card.recurrence?.mode === 'advance_due' ? { readAt: card.updatedAt } : {}),
        });
      }
    } catch (error) {
      this.workspace.report('save', error);
    } finally {
      this.#marking.delete(card.cardId);
    }
    void this.load({ diaries: false });
  }

  /** Makes `rule` what calls a card of `boardId` done; the cards it calls done already leave. */
  async chooseDone(boardId: string, rule: DoneRule): Promise<void> {
    try {
      const changed = await this.workspace.backend.patchContainer(boardId, { doneWhen: rule });
      this.boards = this.boards.map((one) =>
        one.board.id === boardId ? { ...one, board: changed } : one,
      );
      this.workspace.receiveContainer(changed);
      void this.load({ diaries: false });
    } catch (error) {
      this.workspace.report('save', error);
    }
  }

  /** Puts `unit` off to `days` after today, on the reader's own plan of its course. */
  async putOff(unit: TodayUnitEntry, days: number): Promise<void> {
    const course = this.workspace.backend.course;
    const today = this.data?.today;
    if (!course || !today) return;
    const plannedDate = addDays(today as CalendarDate, days);
    await this.#actOnUnit(unit, () =>
      course.putUnitSchedule(
        unit.courseId,
        unit.unitId,
        { plannedDate },
        unit.workspace.workspaceId,
      ),
    );
  }

  /**
   * Marks `unit` complete right from the hub of today. No first review is offered here, as
   * the unit's page offers one: the hub has neither the course's intervals nor room for it.
   */
  async completeUnit(unit: TodayUnitEntry): Promise<void> {
    const course = this.workspace.backend.course;
    if (!course) return;
    await this.#actOnUnit(unit, () =>
      course.putUnitProgress(
        unit.courseId,
        unit.unitId,
        { completed: true },
        unit.workspace.workspaceId,
      ),
    );
  }

  /**
   * Leaves `unit` off the list while `save` is on its way, then reads what is due again. A
   * save refused puts the unit back where it was, so it can be acted on again even when the
   * read after fails; the other units' changes stay.
   */
  async #actOnUnit(unit: TodayUnitEntry, save: () => Promise<unknown>): Promise<void> {
    const unitId = unit.unitId;
    if (this.#unitsActedOn.has(unitId)) return;
    const at = this.data?.units.findIndex((one) => one.unitId === unitId) ?? -1;
    this.#unitsActedOn.add(unitId);
    this.#leave((data) => ({ ...data, units: data.units.filter((one) => one.unitId !== unitId) }));
    let saved = true;
    try {
      await save();
    } catch (error) {
      saved = false;
      this.workspace.report('save', error);
    }
    // Let go and read again in one turn: a read begun before the save is dropped by the next.
    this.#unitsActedOn.delete(unitId);
    if (this.#isClosed()) return;
    if (!saved && at !== -1) {
      this.#leave((data) => {
        if (data.units.some((one) => one.unitId === unitId)) return data;
        const units = [...data.units];
        units.splice(Math.min(at, units.length), 0, unit);
        return { ...data, units };
      });
    }
    void this.load({ diaries: false });
  }

  close(): void {
    this.#closed = true;
    this.#readings += 1;
    this.#diaryReadings += 1;
    this.#stop();
  }

  /** What `today` lists, less the units whose change from here is still on its way. */
  #withoutActedOn(today: AccountToday): AccountToday {
    if (this.#unitsActedOn.size === 0) return today;
    return { ...today, units: today.units.filter((one) => !this.#unitsActedOn.has(one.unitId)) };
  }

  /** Leaves what was acted on off the list: a read on its way, which may have it still, is dropped. */
  #leave(change: (data: AccountToday) => AccountToday): void {
    this.#readings += 1;
    if (this.data) this.data = change(this.data);
  }

  /** The boards of `cards` not read yet; one that cannot be read is left without a way to done. */
  async #readBoards(cards: readonly TodayCardItem[], reading: number): Promise<void> {
    const ids = cards
      .map((card) => card.boardId)
      .filter((id, at, all) => all.indexOf(id) === at && !this.board(id));
    const backend = this.workspace.backend;
    const read = await Promise.all(
      ids.map((id) =>
        Promise.all([backend.container(id), backend.myPermissions(id)]).then(
          ([board, may]): TodayBoard => ({
            board,
            canEdit: may.canEdit,
            canChooseDone: may.canManageProperties,
          }),
          () => undefined,
        ),
      ),
    );
    if (this.#isClosed() || reading !== this.#readings) return;
    const fresh = read.filter((one) => one !== undefined);
    if (fresh.length > 0) this.boards = [...this.boards, ...fresh];
  }

  /** The diaries of the reader's own space, each with its days in a row; none where it is shut. */
  async #readDiaries(): Promise<
    | { kind: 'ok'; diaries: TodayDiary[] }
    | { kind: 'refused'; error: unknown }
    | { kind: 'transient' }
  > {
    const diariesApi = this.workspace.backend.diary;
    const own = this.workspace.workspaces.find((ws) => isOwnSpace(ws) && isOpen(ws));
    if (!diariesApi || !own) return { kind: 'ok', diaries: [] };
    try {
      const volumes =
        this.workspace.info?.id === own.id
          ? this.workspace.containers.filter((container) => container.kind === 'diary')
          : await diariesApi.diaries(own.id);
      const today = dateOfInstant(Date.now(), this.workspace.regional.timeZone);
      const diaries = await Promise.all(
        volumes.map(async (volume) => {
          const runs = await diariesApi.runs(volume.id);
          return {
            workspaceId: own.id,
            diaryId: volume.id,
            title: volume.title,
            streak: streakOf(runs, today).current,
            writtenToday: writtenOn(runs, today),
          };
        }),
      );
      return { kind: 'ok', diaries };
    } catch (error) {
      if (isBackendError(error) && (error.status === 401 || error.status === 403)) {
        return { kind: 'refused', error };
      }
      return { kind: 'transient' };
    }
  }
}
