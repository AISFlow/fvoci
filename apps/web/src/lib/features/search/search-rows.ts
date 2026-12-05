/**
 * The rows of the one list of the search: the places to go to at once
 * (`SearchPlace`: the reader's stars, what they opened last, the boards,
 * wikis, courses, trips and diaries whose title holds what was typed, and the
 * boards the backend found besides), then what the search of bodies found.
 * One row is chosen across all of them: the arrows go from the places into
 * the hits and around.
 */
import type { ContainerKind } from '$lib/logic/wire.ts';
import type { SearchHit } from '$lib/state/content-search.ts';
import type { FavoriteKind } from '$lib/state/favorite-types.ts';

/** In the order they are listed. */
export const PLACE_SECTIONS = ['favorites', 'recent', 'jumps', 'more'] as const;
export type PlaceSection = (typeof PLACE_SECTIONS)[number];

/** A place the search goes to at once; who opens the search says what each is and does. */
export interface SearchPlace {
  /** What it is: a board, a wiki, a starred card. */
  id: string;
  section: PlaceSection;
  title: string;
  /** What a screen reader says of it, where its title alone does not say what it is. */
  label?: string | undefined;
  /** What it is drawn by: as a star is (`FavoriteIcon`). */
  mark: { kind: FavoriteKind; icon: string; containerKind: ContainerKind };
  /** Said after the title: the workspace it is in, or that it is hidden. */
  note?: string | undefined;
  href: string;
  /** Goes there in this tab. */
  go: () => void;
  /** Fetches ahead what going there needs, once. */
  warm?: (() => void) | undefined;
}

export type SearchRow =
  { place: SearchPlace; hit?: undefined } | { hit: SearchHit; place?: undefined };

export function rowKey(row: SearchRow): string {
  return row.place ? `${row.place.section}:${row.place.id}` : `hit:${row.hit.kind}:${row.hit.id}`;
}

/** The places section by section, then the hits. */
export function searchRows(
  places: readonly SearchPlace[],
  hits: readonly SearchHit[],
): SearchRow[] {
  const ordered = placeSections(places).flatMap((section) => section.places);
  return [...ordered.map((place) => ({ place })), ...hits.map((hit) => ({ hit }))];
}

/**
 * The row chosen: the one the reader chose while it is listed; else the first
 * place known from the words themselves; else the first hit; else the first
 * row. The boards the backend finds come late, and never take the place of a
 * hit the reader already sees chosen.
 */
export function activeRow(rows: readonly SearchRow[], chosen: string | undefined): number {
  const at = chosen === undefined ? -1 : rows.findIndex((row) => rowKey(row) === chosen);
  if (at !== -1) return at;
  const known = rows.findIndex((row) => row.place !== undefined && row.place.section !== 'more');
  if (known !== -1) return known;
  const hit = rows.findIndex((row) => row.hit !== undefined);
  return Math.max(0, hit);
}

/** The places in their sections, each section where it has any, with where its rows start. */
export function placeSections(
  places: readonly SearchPlace[],
): { section: PlaceSection; places: SearchPlace[]; start: number }[] {
  const sections: { section: PlaceSection; places: SearchPlace[]; start: number }[] = [];
  let start = 0;
  for (const section of PLACE_SECTIONS) {
    const of = places.filter((place) => place.section === section);
    if (of.length > 0) sections.push({ section, places: of, start });
    start += of.length;
  }
  return sections;
}
