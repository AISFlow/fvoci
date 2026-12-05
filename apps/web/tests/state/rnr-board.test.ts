/**
 * The R&R board in the state (state/rnr-board.ts, features/academic-rnr/
 * materialize.ts): the template made with its six properties and three
 * views; a letter's items added to another board, which is given the
 * properties it lacks (its own "Status" kept and told apart), as one step
 * of the history that undo takes back and redo brings again; the cards'
 * bodies read back; and what a reader cannot do.
 */
import { describe, expect, it, vi } from 'vitest';

import type { DocNode } from '$lib/editor/schema.ts';

import { HEADINGS_EN, sectionsOf } from '$lib/features/academic-rnr/body.ts';
import { cardDraftOf, materialize } from '$lib/features/academic-rnr/materialize.ts';
import { numbered, type RnrItem } from '$lib/features/academic-rnr/model.ts';
import { isRnrBoard, rnrProperties, severityOfLabel, stageOfLabel } from '$lib/logic/rnr-schema.ts';
import { BackendError } from '$lib/state/backend.ts';
import {
  newRnrBoard,
  readRnrBodies,
  RNR_BATCH_LIMIT,
  withRnrProperties,
  readingOrder,
  withPage,
} from '$lib/state/rnr-board.ts';

import { openFirstBoard, settle, setup, STATUS, boardOpened } from './support.ts';

/** The item of `key` among `items`. */
function itemOf(key: string): RnrItem {
  const found = items.find((item) => item.key === key);
  if (!found) throw new Error(`no item ${key}`);
  return found;
}

const items: RnrItem[] = numbered([
  {
    key: 'a',
    source: 'reviewer1',
    severity: 'major',
    title: 'Endogeneity',
    comment: 'Endogeneity. Control for returns.',
    code: '',
  },
  {
    key: 'b',
    source: 'associate',
    severity: 'minor',
    title: 'Contribution',
    comment: 'State the contribution.',
    code: '',
  },
]);

describe('the template', () => {
  it('makes a board with the six properties and the three views, in the sidebar', async () => {
    const { workspace } = setup();
    await workspace.load();
    const made = await newRnrBoard(workspace, { title: '', visibility: 'open' }, workspace.info);
    expect(made?.title).toBe('Journal R&R Revision Matrix');
    expect(made && isRnrBoard(made.cardProperties)).toBe(true);
    const found = rnrProperties(made?.cardProperties ?? []);
    expect(Object.keys(found).sort()).toEqual(
      ['code', 'location', 'owner', 'severity', 'source', 'status'].sort(),
    );
    expect(found.source?.options.map((option) => option.label)).toEqual([
      'Editor',
      'Associate Editor',
      'Reviewer 1',
      'Reviewer 2',
      'Reviewer 3',
    ]);
    expect(found.status?.options.map((option) => stageOfLabel(option.label))).toEqual([
      'todo',
      'analysis',
      'revised',
      'answered',
    ]);
    expect(workspace.sidebar.flatMap((entry) => entry.containers).map((one) => one.id)).toContain(
      made?.id,
    );
    const board = await boardOpened(workspace, made?.id ?? '');
    const views = board.views.map((view) => [view.title, view.fields.viewType]);
    expect(views).toEqual([
      ['Board by reviewer', 'board'],
      ['Response table', 'table'],
      ['Progress kanban', 'board'],
    ]);
    expect(board.views[0]?.fields.groupBy).toBe(found.source?.id);
    expect(board.views[1]?.fields.sort[0]?.propertyId).toBe(found.code?.id);
    expect(board.views[2]?.fields.groupBy).toBe(found.status?.id);
  });

  it('gives the board made, and its views but one, when a later view is refused', async () => {
    const { workspace, backend } = setup();
    await workspace.load();
    const create = backend.createView.bind(backend);
    let calls = 0;
    const refused = vi.spyOn(backend, 'createView').mockImplementation((boardId, view) => {
      calls += 1;
      return calls === 1 ? Promise.reject(new Error('refused')) : create(boardId, view);
    });
    const made = await newRnrBoard(workspace, { title: 'R', visibility: 'open' }, workspace.info);
    refused.mockRestore();
    expect(made?.title).toBe('R');
    expect(workspace.problems.map((problem) => problem.action)).toEqual(['save']);
    const board = await boardOpened(workspace, made?.id ?? '');
    expect(board.views.map((view) => view.fields.viewType)).toEqual(['board', 'board']);
  });

  it('makes nothing without a space', async () => {
    const { workspace } = setup();
    expect(
      await newRnrBoard(workspace, { title: 'x', visibility: 'open' }, undefined),
    ).toBeUndefined();
  });
});

describe('a letter added to another board', () => {
  it('keeps the board’s own Status and gives the R&R properties after it', () => {
    const have = [{ id: STATUS, name: 'Status', type: 'select' as const, options: [] }];
    const next = withRnrProperties(have);
    expect(next[0]).toBe(have[0]);
    expect(next.map((property) => property.name)).toContain('Status (R&R)');
    expect(rnrProperties(next).status?.name).toBe('Status (R&R)');
    expect(withRnrProperties(next)).toEqual(next);
  });

  it('adds its cards in one step: undo deletes them, redo brings them back', async () => {
    const { board, workspace, backend } = await openFirstBoard();
    const before = board.cards.length;
    expect(await materialize(board, items)).toEqual({ ok: true, count: 2 });
    const found = rnrProperties(board.board?.cardProperties ?? []);
    expect(found.code && found.source && found.status).toBeTruthy();
    const added = board.cards.filter((card) => card.title === 'Endogeneity');
    expect(added).toHaveLength(1);
    const values = added[0]?.fields.properties ?? {};
    expect(values[found.code?.id ?? '']).toBe('R1.1');
    const optionOf = (id: unknown) => found.source?.options.find((one) => one.id === id)?.label;
    expect(optionOf(values[found.source?.id ?? ''])).toBe('Reviewer 1');
    const bodies = await readRnrBodies(board, [added[0]?.id ?? ''], () => false);
    expect(sectionsOf(bodies.get(added[0]?.id ?? ''))).toEqual({
      comment: 'Endogeneity. Control for returns.',
      response: '',
      changes: '',
    });
    await workspace.undo.undo();
    expect(board.cards).toHaveLength(before);
    expect((await backend.cards(board.boardId)).length).toBe(before);
    await workspace.undo.redo();
    expect(board.cards).toHaveLength(before + 2);
  });

  it('keeps the cards it made when one is refused, and says how many', async () => {
    const { board, backend } = await openFirstBoard();
    const before = board.cards.length;
    const create = backend.createCard.bind(backend);
    let calls = 0;
    const refused = vi.spyOn(backend, 'createCard').mockImplementation((boardId, draft) => {
      calls += 1;
      return calls === 2 ? Promise.reject(new Error('refused')) : create(boardId, draft);
    });
    expect(await materialize(board, items)).toEqual({ ok: true, count: 1 });
    expect(board.cards).toHaveLength(before + 1);
    // Made in the order of the letter: the associate editor's item, not the reviewer's after it.
    expect(board.cards.some((card) => card.title === 'Contribution')).toBe(true);
    expect(board.cards.some((card) => card.title === 'Endogeneity')).toBe(false);
    expect(board.workspace.problems.map((problem) => problem.action)).toEqual(['save']);
    refused.mockRestore();
  });

  it('gives the board an option for a fourth reviewer the letter names', async () => {
    const { board } = await openFirstBoard();
    const fourth = numbered([{ ...itemOf('a'), key: 'd', source: 'reviewer4' }]);
    expect(await materialize(board, fourth)).toEqual({ ok: true, count: 1 });
    const source = rnrProperties(board.board?.cardProperties ?? []).source;
    const option = source?.options.find((one) => one.label === 'Reviewer 4');
    expect(option).toBeDefined();
    const made = board.cards.find(
      (card) => card.fields.properties[source?.id ?? ''] === option?.id,
    );
    expect(
      made?.fields.properties[rnrProperties(board.board?.cardProperties ?? []).code?.id ?? ''],
    ).toBe('R4.1');
  });

  it('writes its body under the headings of the reader’s language', () => {
    const properties = withRnrProperties([]);
    const draft = cardDraftOf(itemOf('a'), properties, HEADINGS_EN);
    expect(draft.title).toBe('Endogeneity');
    expect(sectionsOf(draft.body).comment).toBe('Endogeneity. Control for returns.');
    expect(Object.keys(draft.properties ?? {})).toHaveLength(4);
  });

  it('refuses more than one batch, and a reader', async () => {
    const { board } = await openFirstBoard();
    const many = Array.from({ length: RNR_BATCH_LIMIT + 1 }, () => itemOf('a'));
    expect(await materialize(board, many)).toEqual({ ok: false, problem: 'too-many' });
    Object.defineProperty(board, 'canEdit', { get: () => false });
    expect(await materialize(board, items)).toEqual({ ok: false, problem: 'read-only' });
  });

  it('undoes past a card another member deleted, and redoes past one brought back', async () => {
    const { board, backend, other, workspace } = await openFirstBoard();
    const before = (await backend.cards(board.boardId)).length;
    expect(await materialize(board, items)).toEqual({ ok: true, count: 2 });
    const made = board.cards.filter((card) => ['Endogeneity', 'Contribution'].includes(card.title));
    const [first, second] = made.map((card) => card.id);
    if (!first || !second) throw new Error('no cards were made');
    await other.batchDeleteCards(board.boardId, [first]);
    await settle();
    // As the server: a batch naming a card no longer on the board is refused whole.
    const remove = backend.batchDeleteCards.bind(backend);
    const deleting = vi
      .spyOn(backend, 'batchDeleteCards')
      .mockImplementation((boardId: string, ids: readonly string[]) =>
        ids.includes(first)
          ? Promise.reject(new BackendError(404, { detail: 'no such card' }))
          : remove(boardId, ids),
      );
    await workspace.undo.undo();
    deleting.mockRestore();
    expect(await backend.cards(board.boardId)).toHaveLength(before);

    // Brought back meanwhile, the first is no longer in the trash: its batch is refused whole.
    await other.batchRestoreCards(board.boardId, [first]);
    await settle();
    const restore = backend.batchRestoreCards.bind(backend);
    const restoring = vi
      .spyOn(backend, 'batchRestoreCards')
      .mockImplementation((boardId: string, ids: readonly string[]) =>
        ids.includes(first)
          ? Promise.reject(new BackendError(404, { detail: 'no such block in the trash' }))
          : restore(boardId, ids),
      );
    await workspace.undo.redo();
    await settle();
    restoring.mockRestore();
    expect(await backend.cards(board.boardId)).toHaveLength(before + 2);
    expect(board.cards.filter((card) => card.id === first || card.id === second)).toHaveLength(2);
  });

  it('leaves out a body it could not read, so that the card reads as unread', async () => {
    const { board, backend } = await openFirstBoard();
    const [readable, failing] = board.cards.map((card) => card.id);
    if (!readable || !failing) throw new Error('the seed has too few cards');
    const read = backend.card.bind(backend);
    const refused = vi
      .spyOn(backend, 'card')
      .mockImplementation((boardId: string, cardId: string) =>
        cardId === failing
          ? Promise.reject(new BackendError(500, { detail: 'down' }))
          : read(boardId, cardId),
      );
    const bodies = await readRnrBodies(board, [readable, failing], () => false);
    refused.mockRestore();
    expect(bodies.has(readable)).toBe(true);
    expect(bodies.has(failing)).toBe(false);
  });

  it('reads no body once stopped', async () => {
    const { board } = await openFirstBoard();
    const ids = board.cards.map((card) => card.id);
    const bodies = await readRnrBodies(board, ids, () => true);
    expect(bodies.size).toBeLessThan(ids.length);
  });
});

describe('a reading of bodies page after page (Codex)', () => {
  it('reads those never read first, and keeps one read before until it is read again', () => {
    const body: DocNode = { type: 'doc', content: [] };
    const read = new Map<string, DocNode | null>([
      ['a', null],
      ['c', body],
    ]);
    expect(readingOrder(['a', 'b', 'c', 'd'], read)).toEqual(['b', 'd', 'a', 'c']);
    const page = new Map<string, DocNode | null>([
      ['b', body],
      ['a', body],
    ]);
    expect([...withPage(read, page, ['a', 'b', 'd'])]).toEqual([
      ['a', body],
      ['b', body],
    ]);
  });
});

describe('an item whose option the board lacks (CodeRabbit)', () => {
  it('is not added without its source where the reader may not add the option', async () => {
    const { board } = await openFirstBoard();
    expect(await materialize(board, numbered([itemOf('a')]))).toEqual({ ok: true, count: 1 });
    const before = board.realCards.length;
    vi.spyOn(board, 'canManageProperties', 'get').mockReturnValue(false);
    const fourth = numbered([{ ...itemOf('b'), key: 'd', source: 'reviewer4' }]);
    expect(await materialize(board, fourth)).toEqual({ ok: false, problem: 'no-schema' });
    expect(board.realCards.length).toBe(before);
  });

  it('is not added without its severity where the reader may not add it, and is where they may', async () => {
    const { board } = await openFirstBoard();
    expect(await materialize(board, numbered([itemOf('a')]))).toEqual({ ok: true, count: 1 });
    const severity = rnrProperties(board.board?.cardProperties ?? []).severity;
    if (!severity) throw new Error('no severity');
    await board.changeBoard(
      (container) => ({
        ...container,
        cardProperties: container.cardProperties.map((property) =>
          property.id === severity.id
            ? {
                ...property,
                options: property.options.filter(
                  (one) => severityOfLabel(one.label) !== 'editorial',
                ),
              }
            : property,
        ),
      }),
      'rnrProperties',
    );
    const editorial = numbered([{ ...itemOf('b'), key: 'e', severity: 'editorial' }]);
    const reader = vi.spyOn(board, 'canManageProperties', 'get').mockReturnValue(false);
    expect(await materialize(board, editorial)).toEqual({ ok: false, problem: 'no-schema' });
    reader.mockRestore();
    expect(await materialize(board, editorial)).toEqual({ ok: true, count: 1 });
    const options = rnrProperties(board.board?.cardProperties ?? []).severity?.options ?? [];
    expect(options.some((one) => severityOfLabel(one.label) === 'editorial')).toBe(true);
  });
});
