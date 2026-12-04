/**
 * The boards of every open workspace whose title has the words, asked of the
 * backend while the search is open: what the titles of this workspace do not
 * offer (a board of another workspace; a title that has the words in another
 * order). Asked a moment after the typing stops; of two answers, only the one
 * to the latest query counts.
 */
import type { Container } from '$lib/logic/wire.ts';

/** How long the typing has to stop before the backend is asked, in milliseconds. */
const PAUSE = 250;

export class BoardSearch {
  found = $state.raw<Container[]>([]);
  /** A query is waiting for its answer: what was found before is no answer to it. */
  pending = $state(false);
  readonly #search: (query: string) => Promise<Container[]>;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #asked = 0;

  constructor(search: (query: string) => Promise<Container[]>) {
    this.#search = search;
  }

  /** The query as it is now; an empty one finds nothing at once. */
  run(query: string): void {
    clearTimeout(this.#timer);
    this.#asked += 1;
    const asked = this.#asked;
    this.found = [];
    if (query.trim() === '') {
      this.pending = false;
      return;
    }
    this.pending = true;
    this.#timer = setTimeout(() => {
      const answer = (found: Container[]): void => {
        if (asked !== this.#asked) return;
        this.found = found;
        this.pending = false;
      };
      // A refusal finds nothing more: the titles of the workspace are still offered.
      void this.#search(query).then(answer, () => {
        answer([]);
      });
    }, PAUSE);
  }

  /** Nothing more is asked, and nothing found is kept. */
  stop(): void {
    clearTimeout(this.#timer);
    this.#asked += 1;
    this.found = [];
    this.pending = false;
  }
}
