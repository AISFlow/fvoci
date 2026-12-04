/**
 * The search of the workspace, opened from the sidebar as well as from the top
 * bar and its keys: the shell provides this (`AppShell.svelte`), the search
 * that the app puts in the top bar attaches to it, and the sidebar offers its
 * button while one is attached. Outside the shell (a part on its own, in a
 * story) there is none, and the sidebar offers nothing.
 */
import { createContext } from 'svelte';

interface Search {
  /** Opens the search, from `from` (the button pressed); whether it opened. */
  open: (from?: HTMLElement) => boolean;
  /** Fetches ahead what the search needs to open, once. */
  warm: () => void;
}

export class SearchOpener {
  #search = $state.raw<Search | undefined>(undefined);

  /** A search is attached, to be opened. */
  get attached(): boolean {
    return this.#search !== undefined;
  }

  /** Attaches the search, until what this returns is called. */
  attach(search: Search): () => void {
    this.#search = search;
    return () => {
      if (this.#search === search) this.#search = undefined;
    };
  }

  open(from?: HTMLElement): boolean {
    return this.#search?.open(from) ?? false;
  }

  warm(): void {
    this.#search?.warm();
  }
}

const [getOpener, setOpener, hasOpener] = createContext<SearchOpener>();

/** The shell's opener, for every part inside it. */
export function provideSearchOpener(): SearchOpener {
  return setOpener(new SearchOpener());
}

/** The shell's opener, or `undefined` outside the shell. */
export function searchOpener(): SearchOpener | undefined {
  return hasOpener() ? getOpener() : undefined;
}
