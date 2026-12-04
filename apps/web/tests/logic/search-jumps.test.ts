import { describe, expect, it } from 'vitest';

import {
  JUMPS_FOUND,
  JUMPS_SHOWN,
  favoriteJumps,
  moreJumps,
  searchJumps,
} from '../../src/lib/logic/search-jumps.ts';

let made = 0;
const container = (
  title: string,
  more: { isTemplate?: boolean; deletedAt?: number; id?: string; workspaceId?: string } = {},
) => ({
  id: more.id ?? `c${String((made += 1))}`,
  workspaceId: more.workspaceId ?? 'here',
  title,
  isTemplate: more.isTemplate ?? false,
  deletedAt: more.deletedAt,
});
const titleOf = (one: { title: string }): string => one.title;

describe('searchJumps', () => {
  const containers = [
    container('Roadmap'),
    container('Road trip template', { isTemplate: true }),
    container('Handbook'),
    container('Old road', { deletedAt: 1 }),
    container('Reading list'),
    container('Meeting notes'),
    container('Study notes'),
  ];

  it('offers the first of them before anything is typed, without templates or deleted ones', () => {
    expect(searchJumps(containers, '  ', titleOf).map(titleOf)).toEqual([
      'Roadmap',
      'Handbook',
      'Reading list',
      'Meeting notes',
      'Study notes',
    ]);
  });

  it('offers those whose title holds what was typed, whatever its case or width', () => {
    expect(searchJumps(containers, 'ROAD', titleOf).map(titleOf)).toEqual(['Roadmap']);
    expect(searchJumps(containers, 'book', titleOf).map(titleOf)).toEqual(['Handbook']);
    expect(searchJumps(containers, '  ｍｅｅｔｉｎｇ ', titleOf).map(titleOf)).toEqual([
      'Meeting notes',
    ]);
    expect(searchJumps(containers, 'nothing', titleOf)).toEqual([]);
  });

  it('offers those whose title starts with it first, the rest in their order', () => {
    const titles = [container('Team notes'), container('Notes of May'), container('Field notes')];
    expect(searchJumps(titles, 'notes', titleOf).map(titleOf)).toEqual([
      'Notes of May',
      'Team notes',
      'Field notes',
    ]);
  });

  it('offers each once, as the sidebar has it first', () => {
    const one = container('Plan');
    expect(searchJumps([one, container('Plan B'), one], 'plan', titleOf)).toHaveLength(2);
  });

  it('offers a few before anything is typed, and more for what is typed', () => {
    const many = Array.from({ length: JUMPS_FOUND + 3 }, (_, index) =>
      container(`Board ${String(index)}`),
    );
    expect(searchJumps(many, '', titleOf)).toHaveLength(JUMPS_SHOWN);
    expect(searchJumps(many, 'board', titleOf)).toHaveLength(JUMPS_FOUND);
  });
});

describe('favoriteJumps', () => {
  const stars = [{ title: 'Ｂｕｄｇｅｔ' }, { title: 'Roadmap' }];

  it('offers every star before anything is typed, then those whose title holds it', () => {
    expect(favoriteJumps(stars, '', titleOf)).toEqual(stars);
    expect(favoriteJumps(stars, 'budget', titleOf)).toEqual([stars[0]]);
  });
});

describe('moreJumps', () => {
  const here = container('Launch plan', { id: 'plan' });
  const renamed = { ...here, title: 'Plan for the launch' };
  const elsewhere = container('Plan elsewhere', { id: 'far', workspaceId: 'there' });

  it('has the boards of other workspaces, and those of this one not offered yet, as it has them', () => {
    const found = moreJumps([here, elsewhere, elsewhere], new Set(), {
      id: 'here',
      containers: [renamed],
    });
    expect(found).toEqual([renamed, elsewhere]);
  });

  it('leaves out what is offered already, and a board this workspace no longer has', () => {
    expect(
      moreJumps([here, elsewhere], new Set(['plan', 'far']), { id: 'here', containers: [] }),
    ).toEqual([]);
    expect(moreJumps([here], new Set(), { id: 'here', containers: [] })).toEqual([]);
  });
});
