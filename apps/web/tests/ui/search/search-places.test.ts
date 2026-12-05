/**
 * The places the search of the workspace offers above what it found, on the
 * backend in memory: all that the search of the sidebar found before it, in
 * one list (the open wikis, courses and trips not joined yet, the hidden
 * ones, the boards of another workspace), and a starred one said once, also
 * where it was opened last.
 */
import { describe, expect, it, vi } from 'vitest';

import { searchPlaces, type PlaceWays } from '../../../src/app/search-places.ts';
import type { SearchPlace } from '$lib/features/search/search-rows.ts';
import type { Favorite } from '$lib/state/favorite-types.ts';
import { createTrip } from '$lib/state/trip.svelte.ts';

import { loadTemplates, setup } from '../../state/support.ts';

function ways(): PlaceWays {
  return {
    favoriteHref: (favorite: Favorite) => `#star-${favorite.targetId}`,
    goToFavorite: vi.fn(),
    containerHref: (container) => `#${container.kind}-${container.id}`,
    jump: vi.fn(),
    warm: vi.fn(),
  };
}

const of = (places: SearchPlace[], section: SearchPlace['section']): SearchPlace[] =>
  places.filter((place) => place.section === section);

describe('the places of the search', () => {
  it('goes to the open wikis, courses and trips the reader has not joined, each once', async () => {
    const { workspace, other, world } = setup(await loadTemplates());
    const shared = world.workspace.id;
    await other.wiki.createWiki(shared, { title: 'Harbor wiki', visibility: 'open' });
    await other.course.createCourse(shared, { title: 'Harbor course', visibility: 'open' });
    await createTrip(other, shared, { title: 'Harbor trip', visibility: 'open' });
    await workspace.load();
    const found = await workspace.searchBoards('harbor');
    const places = searchPlaces(
      workspace,
      { query: 'HARBOR', favorites: [], recents: [], found },
      ways(),
    );
    expect(of(places, 'jumps').map((place) => place.label)).toEqual([
      'Harbor wiki, wiki',
      'Harbor course, course',
      'Harbor trip, trip',
    ]);
    expect(of(places, 'more')).toEqual([]);
  });

  it('says that a hidden one is hidden, and the workspace of a board of another', async () => {
    const { workspace, backend, world } = setup(await loadTemplates());
    const quiet = await createTrip(backend, world.workspace.id, {
      title: 'Quiet trip',
      visibility: 'private',
    });
    const own = (await backend.workspaces()).find((one) => one.kind === 'personal');
    if (!own) throw new Error('no own space');
    const { board: mine } = await backend.createBoard(
      own.id,
      { title: 'Quiet notes of my own', cardProperties: [] },
      { title: 'Board', fields: { viewType: 'board' } as never },
    );
    await workspace.load(world.workspace.id);
    await workspace.hideContainer(quiet.id);
    const found = await workspace.searchBoards('quiet');
    const places = searchPlaces(
      workspace,
      { query: 'quiet', favorites: [], recents: [], found },
      ways(),
    );
    const [hidden] = of(places, 'jumps');
    expect(hidden).toMatchObject({
      id: quiet.id,
      note: 'Hidden',
      label: 'Quiet trip, trip, Hidden',
    });
    expect(of(places, 'more')).toMatchObject([{ id: mine.id, note: 'My space' }]);
  });

  it('says a starred board once, among the stars, and what was opened last only before anything is typed', async () => {
    const { workspace } = setup(await loadTemplates());
    await workspace.load();
    const first = workspace.sidebar.flatMap((entry) => entry.containers)[0];
    if (!first) throw new Error('no board');
    const star: Favorite = {
      targetId: first.id,
      kind: 'container',
      title: first.title,
      icon: '',
      containerId: first.id,
      containerKind: first.kind,
    };
    const typed = searchPlaces(
      workspace,
      { query: first.title, favorites: [star], recents: [star], found: [] },
      ways(),
    );
    expect(of(typed, 'favorites').map((place) => place.id)).toEqual([first.id]);
    expect(of(typed, 'recent')).toEqual([]);
    expect(of(typed, 'jumps').map((place) => place.id)).not.toContain(first.id);
    const before = searchPlaces(
      workspace,
      { query: '', favorites: [], recents: [star], found: [] },
      ways(),
    );
    expect(of(before, 'recent').map((place) => place.id)).toEqual([first.id]);
    // Before anything is typed, what was opened last and is starred is said among the stars alone.
    const second = workspace.sidebar.flatMap((entry) => entry.containers)[1];
    if (!second) throw new Error('no second board');
    const opened: Favorite = { ...star, targetId: second.id, title: second.title };
    const both = searchPlaces(
      workspace,
      { query: '  ', favorites: [star], recents: [star, opened], found: [] },
      ways(),
    );
    expect(of(both, 'favorites').map((place) => place.id)).toEqual([first.id]);
    expect(of(both, 'recent').map((place) => place.id)).toEqual([second.id]);
    expect(both.filter((place) => place.id === first.id)).toHaveLength(1);
  });

  it('goes, and fetches ahead, by the ways it was given', async () => {
    const { workspace } = setup(await loadTemplates());
    await workspace.load();
    const given = ways();
    const [jump] = searchPlaces(
      workspace,
      { query: '', favorites: [], recents: [], found: [] },
      given,
    );
    if (!jump) throw new Error('no place');
    expect(jump.href).toBe(`#${jump.mark.containerKind}-${jump.id}`);
    jump.warm?.();
    jump.go();
    expect(given.warm).toHaveBeenCalledWith(
      expect.objectContaining({ kind: jump.mark.containerKind }),
    );
    expect(given.jump).toHaveBeenCalledWith(expect.objectContaining({ id: jump.id }));
  });
});
