/**
 * The comparison's summary put into the body the studio was opened from:
 * the report (model.ts) of the sections that changed, no more rows than a
 * body's table takes, the first key changes, as Markdown read into the
 * body's blocks (a heading, tables, callouts). Measured first as the room
 * would be sent it (`insertMarkdown`): one that would pass the room's limit
 * is refused, and the studio says so.
 */
import type { Editor } from '@tiptap/core';

import { insertMarkdown, type Inserted } from '$lib/editor/body-insert.ts';
import { MAX_TABLE_ROWS } from '$lib/editor/table-grid.ts';

import type { Comparison } from '../compare/compare.ts';

import { reportMarkdown } from './markdown.ts';
import { buildReport, type ReportScope, type ReportWords } from './model.ts';

/** What the body's summary holds: the changes alone, as many rows as a body's table takes, a few key changes. */
export const BODY_SCOPE: ReportScope = {
  changesOnly: true,
  rows: MAX_TABLE_ROWS - 1,
  callouts: 8,
  sentences: 3,
  characters: 400,
};

/** The Markdown of the body's summary, its title a heading of the second level. */
export const bodySummary = (comparison: Comparison, words: ReportWords): string =>
  reportMarkdown(buildReport(comparison, words, BODY_SCOPE), 2);

/** Puts the summary at the body's caret, or says why not. */
export const insertSummary = (
  editor: Editor | undefined,
  comparison: Comparison,
  words: ReportWords,
): Inserted => insertMarkdown(editor, bodySummary(comparison, words));
