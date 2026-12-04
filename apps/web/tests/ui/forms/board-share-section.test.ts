/**
 * Where a board's share dialog draws its intake forms: for a board that is no
 * template, to a reader who manages its sharing.
 */
import { expect, it } from 'vitest';

import { sectionBoard } from '$lib/features/shell/board-share-section.ts';

import { createTestBoard } from '../../logic/support/factory.ts';

it('draws the forms of a board its admin shares, and of no template, wiki or other reader', () => {
  const board = createTestBoard();
  expect(sectionBoard(board, true)).toBe(board);
  expect(sectionBoard(board, false)).toBeUndefined();
  expect(sectionBoard({ ...board, isTemplate: true }, true)).toBeUndefined();
  expect(sectionBoard({ ...board, kind: 'wiki' }, true)).toBeUndefined();
  expect(sectionBoard(undefined, true)).toBeUndefined();
});
