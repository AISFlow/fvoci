/**
 * The dialog of the search as one list: the places to go to at once, then
 * what was found, the arrows going through both and around, Enter going to
 * the row chosen, and what is said when neither has anything.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

import type { SearchPlace } from '$lib/features/search/search-rows.ts';
import { SearchSession } from '$lib/features/search/search-session.svelte.ts';
import SearchDialog from '$lib/features/search/SearchDialog.svelte';
import type { SearchHit } from '$lib/state/content-search.ts';

beforeAll(() => {
  // jsdom lays nothing out: the chosen row is scrolled to in a browser alone.
  Element.prototype.scrollIntoView = vi.fn();
});

afterEach(() => {
  cleanup();
});

const hit = (id: string): SearchHit => ({
  id,
  kind: 'card',
  containerId: 'b',
  containerKind: 'board',
  title: `Card ${id}`,
  snippet: [],
});

const place = (id: string, section: SearchPlace['section'], go = vi.fn()): SearchPlace => ({
  id,
  section,
  title: `Board ${id}`,
  mark: { kind: 'container', icon: '', containerKind: 'board' },
  href: `#${id}`,
  go,
});

async function shown(places: SearchPlace[], hits: SearchHit[], searches = true) {
  const onGo = vi.fn();
  const session = new SearchSession({
    find: () => Promise.resolve(hits),
    searches: () => searches,
  });
  render(SearchDialog, {
    props: {
      open: true,
      session,
      containerOf: () => 'Board',
      hrefOf: (one: SearchHit) => `#hit-${one.id}`,
      onGo,
      returnTo: () => undefined,
      locale: 'en',
      places,
    },
  });
  const field = await screen.findByTestId('search-field');
  return { field, onGo, session };
}

const chosen = (): Element | null => document.querySelector('[aria-selected="true"]');

describe('the one list of the search', () => {
  it('goes by the arrows from the places into the hits and around, and Enter goes to the row chosen', async () => {
    const goPlan = vi.fn();
    const { field, onGo } = await shown(
      [place('plan', 'jumps', goPlan), place('far', 'more')],
      [hit('1'), hit('2')],
    );
    await fireEvent.input(field, { target: { value: 'plan' } });
    await waitFor(() => {
      expect(document.querySelectorAll('[data-search-hit]')).toHaveLength(2);
    });
    const rows = screen.getAllByRole('option');
    expect(rows.map((row) => row.textContent.trim().split('\n')[0])).toEqual([
      'Board plan',
      'Board far',
      expect.stringContaining('Card 1'),
      expect.stringContaining('Card 2'),
    ]);
    expect(chosen()).toBe(rows[0]);
    expect(field).toHaveAttribute('aria-activedescendant', rows[0]?.id);
    expect(screen.getByRole('group', { name: 'Jump to' })).toBeInTheDocument();
    expect(screen.getByRole('group', { name: 'More boards' })).toBeInTheDocument();
    expect(screen.getByRole('group', { name: 'Content & cards' })).toBeInTheDocument();

    await fireEvent.keyDown(field, { key: 'ArrowDown' });
    await fireEvent.keyDown(field, { key: 'ArrowDown' });
    expect(chosen()).toBe(rows[2]);
    expect(field).toHaveAttribute('aria-activedescendant', rows[2]?.id);
    await fireEvent.keyDown(field, { key: 'ArrowDown' });
    await fireEvent.keyDown(field, { key: 'ArrowDown' });
    expect(chosen()).toBe(rows[0]);
    await fireEvent.keyDown(field, { key: 'ArrowUp' });
    expect(chosen()).toBe(rows[3]);
    await fireEvent.keyDown(field, { key: 'Enter' });
    expect(onGo).toHaveBeenCalledWith(hit('2'));
    expect(goPlan).not.toHaveBeenCalled();
  });

  it('goes to a place by Enter at once, without waiting for the hits', async () => {
    const goPlan = vi.fn();
    const { field, onGo } = await shown([place('plan', 'jumps', goPlan)], [hit('1')]);
    await fireEvent.input(field, { target: { value: 'plan' } });
    await fireEvent.keyDown(field, { key: 'Enter' });
    expect(goPlan).toHaveBeenCalledOnce();
    expect(onGo).not.toHaveBeenCalled();
  });

  it('says it found nothing only when neither places nor hits are there', async () => {
    const { field } = await shown([], []);
    await fireEvent.input(field, { target: { value: 'nothing' } });
    await waitFor(() => {
      expect(screen.getAllByText('Nothing found.').length).toBeGreaterThan(0);
    });
    cleanup();
    const again = await shown([place('plan', 'jumps')], []);
    await fireEvent.input(again.field, { target: { value: 'plan' } });
    await waitFor(() => {
      expect(screen.getByTestId('search-said')).toHaveTextContent('Found: 1');
    });
    expect(screen.queryAllByText('Nothing found.')).toEqual([]);
  });

  it('where bodies are not searched, has no kinds and says it goes by titles', async () => {
    await shown([place('plan', 'jumps')], [hit('1')], false);
    expect(screen.queryByTestId('search-kinds')).toBeNull();
    expect(screen.getByTestId('search-hint')).toHaveTextContent(
      'Type a title to go to a board, wiki, course, trip or diary.',
    );
    expect(screen.getByTestId('search-field')).toHaveAttribute(
      'placeholder',
      'Go to a board, wiki, course or trip…',
    );
  });
});

describe('the row chosen, afresh', () => {
  const titleOf = (row: Element | null): string | undefined =>
    row?.querySelector('[data-place-title]')?.textContent ?? undefined;

  it('is the first again when the search opens again, when the words change and when the kind does', async () => {
    const { field, rerender } = await shownWith([place('a', 'jumps'), place('b', 'jumps')]);
    await fireEvent.keyDown(field, { key: 'ArrowDown' });
    expect(titleOf(chosen())).toBe('Board b');

    await fireEvent.input(field, { target: { value: 'Board' } });
    expect(titleOf(chosen())).toBe('Board a');

    await fireEvent.keyDown(field, { key: 'ArrowDown' });
    await fireEvent.click(screen.getByRole('radio', { name: 'Cards' }));
    expect(titleOf(chosen())).toBe('Board a');

    await fireEvent.keyDown(field, { key: 'ArrowDown' });
    expect(titleOf(chosen())).toBe('Board b');
    await rerender({ open: false });
    await waitFor(() => {
      expect(screen.queryByTestId('search-dialog')).toBeNull();
    });
    await rerender({ open: true });
    await screen.findByTestId('search-field');
    expect(titleOf(chosen())).toBe('Board a');
  });
});

describe('a new tab while newer words are searched for', () => {
  it('opens no hit of the words before, and a place at once', async () => {
    const opened = vi.spyOn(window, 'open').mockReturnValue(null);
    let answer = (_hits: SearchHit[]): void => undefined;
    const find = vi
      .fn<() => Promise<SearchHit[]>>()
      .mockResolvedValueOnce([hit('1')])
      .mockImplementation(
        () =>
          new Promise<SearchHit[]>((resolve) => {
            answer = resolve;
          }),
      );
    const { field, session, rerender } = await shownWith([], find);
    await fireEvent.input(field, { target: { value: 'first' } });
    await waitFor(() => {
      expect(document.querySelectorAll('[data-search-hit]')).toHaveLength(1);
    });
    await fireEvent.input(field, { target: { value: 'first words' } });
    await waitFor(() => {
      expect(session.status).toBe('searching');
    });
    // The hit of "first" is still shown, and chosen: it is not of the words now.
    expect(chosen()).toHaveAttribute('data-search-hit');
    await fireEvent.keyDown(field, { key: 'Enter', ctrlKey: true });
    expect(opened).not.toHaveBeenCalled();

    // A place is of the words as they are: it opens at once.
    await rerender({ places: [place('plan', 'jumps')] });
    expect(chosen()).toHaveAttribute('data-search-place', 'plan');
    await fireEvent.keyDown(field, { key: 'Enter', ctrlKey: true });
    expect(opened).toHaveBeenCalledWith('#plan', '_blank', 'noopener');
    answer([]);
    opened.mockRestore();
  });
});

/** The dialog open over `places`, its session asking `find`. */
async function shownWith(
  places: SearchPlace[],
  find: () => Promise<SearchHit[]> = () => Promise.resolve([]),
) {
  const session = new SearchSession({ find });
  const made = render(SearchDialog, {
    props: {
      open: true,
      session,
      containerOf: () => 'Board',
      hrefOf: (one: SearchHit) => `#hit-${one.id}`,
      onGo: vi.fn(),
      returnTo: () => undefined,
      locale: 'en',
      places,
    },
  });
  const field = await screen.findByTestId('search-field');
  return { field, session, rerender: made.rerender };
}
