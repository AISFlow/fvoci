/**
 * References: what the body of a card names of the cards and pages of its
 * workspace. A body holds an identifier and nothing else; what it names, and
 * whether the reader may see it, is asked of the backend for the reader, as
 * things are then.
 */
import { cardIcon, type Card, type ContainerKind, type ViewType } from '../logic/wire.ts';
import { isCardBlock, type Change } from './backend.ts';
import type { VersionsOfBodies } from './body-versions.ts';
import type { Paging } from './trash-reads.ts';

/**
 * A card, page or unit as a reference shows it: what it is, what it is called,
 * and where it is. A view of a board is told of too, as the board view of a
 * body shows it (with its board's title and how it shows its cards); no
 * reference names one.
 */
export interface LinkedBlock {
  id: string;
  kind: 'card' | 'page' | 'unit' | 'view';
  title: string;
  /** Its icon; empty for none. */
  icon: string;
  /** The board, wiki or course it is on. No reference names an entry of a diary. */
  containerId: string;
  containerKind: ContainerKind;
  /** A card's number on its board; none for a page or a unit. */
  number?: number;
  /** A view's board's title; told of a view alone. */
  containerTitle?: string;
  /** How a view shows its cards; told of a view alone. */
  viewType?: ViewType;
}

/** How many references are resolved in one request (the server's limit). */
export const REFERENCES_AT_ONCE = 100;

export interface References {
  /**
   * The cards and pages among `ids` (at most `REFERENCES_AT_ONCE`) that the
   * reader may see now. Whatever else an identifier names is left out, and
   * nothing says why: nothing there, in the trash, or not the reader's to see.
   */
  resolve(workspaceId: string, ids: readonly string[]): Promise<LinkedBlock[]>;
  /**
   * The cards and pages the reader may see whose body, or a comment on which,
   * names the block: the oldest first, a page of them. 404 for a block the
   * reader may not see, as for none.
   */
  to(workspaceId: string, blockId: string, paging?: Paging): Promise<LinkedBlock[]>;
  /**
   * The cards and pages the reader may see whose title has every word of
   * `term`, twenty at most, the one changed last first; for an empty term the
   * ones changed last.
   */
  search(workspaceId: string, term: string): Promise<LinkedBlock[]>;
  /**
   * The card of the board whose number it is (`#12`), if the reader may see
   * it; nothing for none, as for one in the trash, a template, or a board the
   * reader may not see.
   */
  numbered(workspaceId: string, boardId: string, number: number): Promise<LinkedBlock | undefined>;
}

/** What a backend keeps of the bodies of its cards: their versions, and what they name. */
export interface OfBodies extends VersionsOfBodies {
  readonly references: References;
}

/** How many cards of the open board are offered before anything is typed. */
const OFFERED_UNASKED = 8;

/** A card of a board the reader holds, as a reference shows it. */
export function linkedOfCard(card: Card): LinkedBlock {
  return {
    id: card.id,
    kind: 'card',
    title: card.title,
    icon: cardIcon(card),
    containerId: card.containerId,
    containerKind: 'board',
    ...(card.number === undefined ? {} : { number: card.number }),
  };
}

/** The cards of the board that were changed last, as references show them; templates left out. */
export function recentLinkedCards(cards: readonly Card[]): LinkedBlock[] {
  return [...cards]
    .sort((a, b) => b.updatedAt - a.updatedAt || a.id.localeCompare(b.id))
    .slice(0, OFFERED_UNASKED)
    .map(linkedOfCard);
}

/** Extracts updated `LinkedBlock` entries from a `blocks`, `pages`, or `units` live change event. */
export function linkedBlocksOfChange(
  change: Change,
  previousNumber: (id: string) => number | undefined,
): LinkedBlock[] {
  if (change.kind === 'blocks') {
    return change.blocks.filter(isCardBlock).map((block) => {
      const number = block.number ?? previousNumber(block.id);
      return {
        id: block.id,
        kind: 'card',
        title: block.title,
        icon: cardIcon(block),
        containerId: block.containerId,
        containerKind: 'board',
        ...(number === undefined ? {} : { number }),
      };
    });
  }
  if (change.kind === 'pages') {
    return change.pages.map((page) => ({
      id: page.id,
      kind: 'page',
      title: page.title,
      icon: page.icon,
      containerId: page.wikiId,
      containerKind: 'wiki',
    }));
  }
  if (change.kind === 'units') {
    return change.units
      .filter((unit) => unit.kind === 'unit')
      .map((unit) => ({
        id: unit.id,
        kind: 'unit',
        title: unit.title,
        icon: '',
        containerId: unit.courseId,
        containerKind: 'course',
      }));
  }
  return [];
}
