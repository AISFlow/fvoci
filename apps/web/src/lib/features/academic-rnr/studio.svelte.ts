/**
 * What the R&R studio holds for a board while the page is open: the letter
 * read and its items as the reader corrects them, the letter's particulars,
 * which items the matrix shows, and the bodies of the board's R&R cards as
 * last read. Kept by board (`studioFor`), so that closing the studio and
 * opening it again finds them as they were; nothing of it is saved.
 */
import type { DocNode } from '$lib/editor/schema.ts';
import { getLocale } from '$lib/i18n/paraglide/runtime.js';
import type { BoardStore } from '$lib/state/board.svelte.ts';
import { referenceTitles } from '$lib/state/reference-titles.svelte.ts';
import { readingOrder, readRnrBodies, RNR_READ_LIMIT, withPage } from '$lib/state/rnr-board.ts';
import { mentionedIn } from '$lib/state/user-names.ts';

import type { InlineNames } from './body.ts';
import { NO_BODIES, type EntryFilter } from './coverage.ts';
import type { LetterMeta } from './export/letter.ts';
import { materialize, type Materialized } from './materialize.ts';
import { mergeUp, numbered, splitAt, titleOf, type ItemPatch, type RnrItem } from './model.ts';
import { readDecisionLetter } from './parse/decision-letter.ts';
import { readLetterFile, type LetterFileProblem } from './parse/letter-file.ts';
import { SAMPLE_LETTER } from './parse/sample.ts';

export type StudioTab = 'import' | 'matrix' | 'letter';

export class RnrStudio {
  tab = $state<StudioTab>('import');
  #text = $state('');
  /** The letter as pasted, or as read from a file or the sample: the paste field shows it. */
  get text(): string {
    return this.#text;
  }
  /** Typed (or read): a file still being read is let go, so that it does not replace what was typed. */
  set text(value: string) {
    this.#text = value;
    this.#fileReadings += 1;
  }
  items = $state.raw<RnrItem[]>([]);
  /** The items are being added to the board: the import is not changed meanwhile. */
  adding = $state(false);
  /** Paragraphs the last reading passed over (greetings, summaries). */
  passedOver = $state(0);
  /** The last reading was cut short (too long a letter, too many items). */
  cut = $state(false);
  /** Whether a letter was read and gave nothing. */
  nothing = $state(false);
  fileProblem = $state<LetterFileProblem | undefined>();
  meta = $state<LetterMeta>({
    journal: '',
    manuscriptId: '',
    manuscriptTitle: '',
    round: 1,
    opening: '',
    language: getLocale() === 'ko' ? 'ko' : 'en',
  });
  filter = $state<EntryFilter>('all');
  /** The bodies of the board's R&R cards as last read, by card. */
  bodies = $state.raw<ReadonlyMap<string, DocNode | null>>(NO_BODIES);
  readingBodies = $state(false);

  /** Readings of files begun, and changes of the text: a file's letter is taken only if neither came after. */
  #fileReadings = 0;
  /** Readings of bodies begun: only the latest one's bodies are kept. */
  #bodyReadings = 0;
  /** Changes of the items: an add that ends finds whether they changed while it ran. */
  #revision = 0;

  /** The items now `items`, as a change. */
  #set(items: RnrItem[]): void {
    this.items = items;
    this.#revision += 1;
  }

  /** Reads `text` as a decision letter; its items replace those shown. */
  read(text: string): void {
    this.#fileReadings += 1;
    this.fileProblem = undefined;
    this.text = text;
    const read = readDecisionLetter(text);
    this.#set(read.items);
    this.passedOver = read.passedOver;
    this.cut = read.cut;
    this.nothing = text.trim() !== '' && read.items.length === 0;
  }

  useSample(): void {
    this.read(SAMPLE_LETTER);
  }

  /** Reads a letter chosen as a file; one chosen after it wins. */
  async readFile(file: File): Promise<void> {
    this.#fileReadings += 1;
    const ticket = this.#fileReadings;
    this.fileProblem = undefined;
    const read = await readLetterFile(file);
    if (ticket !== this.#fileReadings) return;
    if (!read.ok) {
      this.fileProblem = read.problem;
      return;
    }
    this.read(read.text);
  }

  /** Where the item of `key` is among the items; -1 where it is not. */
  #at(key: string): number {
    return this.items.findIndex((item) => item.key === key);
  }

  /** Changes the item of `key`: its source or severity, or its title. */
  change(key: string, patch: ItemPatch): void {
    this.#set(
      numbered(this.items.map((item) => (item.key === key ? { ...item, ...patch } : item))),
    );
  }

  /** Joins the item of `key` to the one before it (of its source). */
  merge(key: string): void {
    this.#set(numbered(mergeUp(this.items, this.#at(key))));
  }

  split(key: string): void {
    this.#set(numbered(splitAt(this.items, this.#at(key))));
  }

  drop(key: string): void {
    this.#set(numbered(this.items.filter((item) => item.key !== key)));
  }

  /** Keeps the items of `keys` alone: those not added to the board yet. */
  keep(keys: readonly string[]): void {
    this.#set(numbered(this.items.filter((item) => keys.includes(item.key))));
  }

  /** Gives every item its title from its comment again. */
  retitle(): void {
    this.#set(this.items.map((item) => ({ ...item, title: titleOf(item.comment) })));
  }

  /**
   * Adds `asked` (the items as shown, coded after the board's) to the board
   * as cards. Those added leave the list, unless the items were changed (a
   * letter read, an item edited) while they were being added: then the list
   * is as the reader left it.
   */
  async add(board: BoardStore, asked: readonly RnrItem[]): Promise<Materialized | undefined> {
    if (this.adding || asked.length === 0) return undefined;
    this.adding = true;
    const revision = this.#revision;
    try {
      const made = await materialize(board, asked);
      if (made.ok && revision === this.#revision) {
        // Added in order: those after the first refused stay, to be added again.
        if (made.count < asked.length) {
          this.keep(asked.slice(made.count).map((item) => item.key));
        } else this.clear();
      }
      return made;
    } finally {
      this.adding = false;
    }
  }

  clear(): void {
    this.#fileReadings += 1;
    this.text = '';
    this.#set([]);
    this.passedOver = 0;
    this.cut = false;
    this.nothing = false;
    this.fileProblem = undefined;
  }

  /**
   * Reads the bodies of `cardIds` on `board` (an open card's body settled
   * first, so that what was just typed is read), a page of
   * `RNR_READ_LIMIT` at a time, those never read first, each page kept as
   * it comes: a board of any number of items has every body read. A body
   * read before stays until it is read again. A reading begun after it, or
   * the studio closed (`stop`), leaves what it reads unkept.
   */
  async readBodies(board: BoardStore, cardIds: readonly string[]): Promise<void> {
    this.#bodyReadings += 1;
    const ticket = this.#bodyReadings;
    this.readingBodies = true;
    const stopped = (): boolean => ticket !== this.#bodyReadings;
    try {
      await board.openCard?.settleBody();
      if (stopped()) return;
      this.bodies = withPage(this.bodies, NO_BODIES, cardIds);
      const order = readingOrder(cardIds, this.bodies);
      for (let at = 0; at < order.length; at += RNR_READ_LIMIT) {
        const page = await readRnrBodies(board, order.slice(at, at + RNR_READ_LIMIT), stopped);
        if (stopped()) return;
        this.bodies = withPage(this.bodies, page, cardIds);
        // Whom the bodies mention is named in the letter: their names are asked for.
        const mentioned = [...page.values()].flatMap(mentionedIn);
        if (mentioned.length > 0) void board.workspace.learnUsers(mentioned);
      }
    } finally {
      if (!stopped()) this.readingBodies = false;
    }
  }

  /** Lets go of any reading of bodies under way. */
  stop(): void {
    this.#bodyReadings += 1;
    this.readingBodies = false;
  }
}

/**
 * How the bodies of `board`'s cards name people and what they lead to: a
 * mentioned user by the name the workspace knows, a referenced card or page
 * by its title (a card without one by its number). Read in a derivation, it
 * runs again as the names arrive.
 */
export function namesOf(board: BoardStore): InlineNames {
  const titles = referenceTitles(board.workspace);
  return {
    user: (userId) => board.workspace.userName(userId),
    reference: (id) => {
      // A reference a reader by a link may not follow has no id: there is nothing to ask.
      if (id === '') return undefined;
      const linked = titles.of(id);
      if (!linked) return undefined;
      if (linked.title.trim() !== '') return linked.title;
      return linked.number === undefined ? undefined : `#${String(linked.number)}`;
    },
  };
}

const studios = new WeakMap<BoardStore, RnrStudio>();

/** The studio of `board`, made on its first opening. */
export function studioFor(board: BoardStore): RnrStudio {
  let studio = studios.get(board);
  if (!studio) {
    studio = new RnrStudio();
    studios.set(board, studio);
  }
  return studio;
}
