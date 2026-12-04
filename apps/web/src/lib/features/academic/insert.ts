/**
 * What the studio puts into the body it was opened from: blocks (a table,
 * its notes, a reference list) at the caret, in place of the line when the
 * line is empty (as after `/`), and a citation as text at the caret. Each is
 * a step of the body's undo of its own, in a shared body too, where Yjs
 * keeps the history (`dispatchIsolatedHistory`): nothing typed just before
 * or after is undone with it. It is typed by the reader, and goes to the
 * others as typing does.
 *
 * A shared body's room takes no single change over `ROOM_LIMITS.updateBytes`
 * (64 KiB): a larger one would be made, sent, and taken back. So what is put
 * in is measured first as the room would be sent it (with the halves of a
 * paragraph it splits), and refused when it comes near that, as a table too
 * large for the body's grid is.
 */
import { selectionToInsertionEnd, type Editor } from '@tiptap/core';
import { Fragment, type ResolvedPos, type Schema } from '@tiptap/pm/model';
import type { EditorState, Transaction } from '@tiptap/pm/state';
import { ReplaceStep } from '@tiptap/pm/transform';
import { prosemirrorJSONToYXmlFragment } from '@tiptap/y-tiptap';
import { createSubscriber } from 'svelte/reactivity';
import * as Y from 'yjs';

import { BODY_FIELD } from '$lib/editor/body-editor.ts';
import { dispatchIsolatedHistory } from '$lib/editor/body-tidy.ts';
import { readMarkdown } from '$lib/editor/markdown-paste.ts';
import type { DocNode } from '$lib/editor/schema.ts';
import { MAX_TABLE_COLUMNS, MAX_TABLE_ROWS } from '$lib/editor/table-grid.ts';
import { ROOM_LIMITS } from '$lib/logic/doc-room-waits.ts';

import { widthOf, type AcademicTable } from './table/model.ts';

/** The most rows and columns a table in a body holds (table-grid.ts). */
export const BODY_TABLE_LIMITS = { rows: MAX_TABLE_ROWS, columns: MAX_TABLE_COLUMNS } as const;

/**
 * The most bytes what the studio puts in may take, measured as `updateBytesOf`
 * does: the room's limit, less a margin for what the change itself adds
 * (where it goes in the document, the line it replaces), and for a writer
 * whose clock has passed 2^28.
 */
export const BODY_UPDATE_BYTES = ROOM_LIMITS.updateBytes - 8 * 1024;

/** What came of putting something into the body. */
export type Inserted = 'inserted' | 'too-large' | 'not-writable';

/**
 * Whether a body's table holds `table`: Markdown joins its header rows into
 * one. A larger one would be read as paragraphs of cells, not as a table.
 */
export const fitsInBody = (table: AcademicTable): boolean =>
  1 + table.body.length <= MAX_TABLE_ROWS && widthOf(table) <= MAX_TABLE_COLUMNS;

/** Whether the body takes a change now. */
export const canWrite = (editor: Editor | undefined): editor is Editor =>
  editor !== undefined && !editor.isDestroyed && editor.isEditable;

/** The subscriber of each editor `canWriteNow` has read. */
const followed = new WeakMap<Editor, () => void>();

/**
 * `canWrite`, read again in an effect or the template whenever the editor
 * takes a change, is updated, or is destroyed (a room joined again makes a
 * new one).
 */
export function canWriteNow(editor: Editor | undefined): editor is Editor {
  if (editor) {
    let subscribe = followed.get(editor);
    if (!subscribe) {
      subscribe = createSubscriber((update) => {
        const events = ['transaction', 'update', 'destroy'] as const;
        for (const event of events) editor.on(event, update);
        return () => {
          for (const event of events) editor.off(event, update);
        };
      });
      followed.set(editor, subscribe);
    }
    subscribe();
  }
  return canWrite(editor);
}

/** The largest id a Y document's client has: written into every part of an update, at its longest. */
const LONGEST_CLIENT = 0xffff_ffff;

/**
 * A clock written in four bytes, as every clock from it to 2^28 is: what a
 * client has written in one session, counted in characters and nodes.
 */
const LONG_CLOCK = 2 ** 21;

/**
 * The bytes `content` (blocks of a body) takes as one change to a shared
 * body: what its room is sent, at most, when that change writes `content`
 * and nothing else anew. Each part of an update names the part it follows
 * and the one it is in by their client and clock, each in as many bytes as
 * it needs: the client's random id one to five, the clock more the more the
 * client has written. So it is measured as written by the longest id, after
 * one part of `LONG_CLOCK` (left out of the count): a body's own change is
 * never larger, unless its writer has written 2^28 since joining.
 *
 * A change that splits a line (blocks put in the middle of a paragraph)
 * writes more than what it puts in: pass the halves it leaves too
 * (`halvesOf`), as `insertBlocks` does.
 */
export function updateBytesOf(schema: Schema, content: readonly DocNode[]): number {
  const doc = new Y.Doc();
  doc.clientID = LONGEST_CLIENT;
  try {
    doc.getText('clock').insert(0, ' '.repeat(LONG_CLOCK));
    const before = Y.encodeStateVector(doc);
    const body = { type: 'doc', content: [...content] };
    prosemirrorJSONToYXmlFragment(schema, body, doc.getXmlFragment(BODY_FIELD));
    return Y.encodeStateAsUpdate(doc, before).length;
  } finally {
    doc.destroy();
  }
}

/**
 * The change that puts `fragment` at the caret: in place of the caret's line
 * when it is empty, above it when the caret starts a line with text (as
 * `insertContentAt` puts blocks), and the caret after what went in.
 */
function blocksAt(state: EditorState, fragment: Fragment): Transaction {
  const { $from, to } = state.selection;
  const emptyLine = $from.depth > 0 && $from.parent.isTextblock && $from.parent.content.size === 0;
  let from = emptyLine ? $from.before() : to;
  const end = emptyLine ? $from.after() : to;
  const $to = state.doc.resolve(to);
  if (
    !emptyLine &&
    $to.parentOffset === 0 &&
    $to.parent.isTextblock &&
    $to.parent.content.size > 0
  ) {
    from = Math.max(0, to - 1);
  }
  const tr = state.tr.replaceWith(from, end, fragment);
  selectionToInsertionEnd(tr, tr.steps.length - 1, -1);
  return tr;
}

/** The rest of the node at `depth` above `$at`, before (`side` -1) or after (1) it, as a node of its own. */
function restOf($at: ResolvedPos, depth: number, side: -1 | 1): DocNode {
  const from = side < 0 ? $at.start(depth) : $at.pos;
  const to = side < 0 ? $at.pos : $at.end(depth);
  return $at.node(depth).copy($at.doc.slice(from, to).content).toJSON() as DocNode;
}

/** Whether nothing but the ends of nodes lies between `$at` and the start (-1) or end (1) of the node at `depth`. */
function bareTo($at: ResolvedPos, depth: number, side: -1 | 1): boolean {
  const gap = side < 0 ? $at.pos - $at.start(depth) : $at.end(depth) - $at.pos;
  return gap === $at.depth - depth;
}

/**
 * The halves `tr` (`blocksAt`) leaves of what it splits to put blocks in:
 * the caret's paragraph, and the list, quote, or table around it when the
 * blocks cannot go inside (to the top of the body then). The body's binding
 * keeps one half in the node it had and writes the other anew, which one by
 * how much of each matches, so both are counted. None when there is no
 * split: blocks put between lines, or at the very start or end of what
 * would be split, whose other half is the node as it was.
 */
function halvesOf(state: EditorState, tr: Transaction): DocNode[] {
  const step = tr.steps[0];
  const $to = state.doc.resolve(state.selection.to);
  if (!(step instanceof ReplaceStep)) return $to.depth > 0 ? [$to.node(1).toJSON() as DocNode] : [];
  const { openStart, openEnd } = step.slice;
  if (openStart === 0 || openEnd === 0) return [];
  const $start = state.doc.resolve(step.from);
  const $end = state.doc.resolve(step.to);
  const head = $start.depth - openStart + 1;
  const tail = $end.depth - openEnd + 1;
  if (head < 1 || tail < 1 || bareTo($start, head, -1) || bareTo($end, tail, 1)) return [];
  return [restOf($start, head, -1), restOf($end, tail, 1)];
}

/**
 * Puts `content` (blocks of a body) at the caret, replacing the caret's line
 * when it is empty. Measured with what the change writes besides: the halves
 * of a paragraph it splits.
 */
export function insertBlocks(editor: Editor | undefined, content: readonly DocNode[]): Inserted {
  if (!canWrite(editor) || content.length === 0) return 'not-writable';
  const fragment = Fragment.fromArray(content.map((node) => editor.schema.nodeFromJSON(node)));
  const halves = halvesOf(editor.state, blocksAt(editor.state, fragment));
  if (updateBytesOf(editor.schema, [...content, ...halves]) > BODY_UPDATE_BYTES) return 'too-large';
  const done = dispatchIsolatedHistory(editor.view, (state) => blocksAt(state, fragment));
  return done ? 'inserted' : 'not-writable';
}

/** Puts the blocks `markdown` stands for at the caret, as `insertBlocks` does. */
export const insertMarkdown = (editor: Editor | undefined, markdown: string): Inserted =>
  insertBlocks(editor, readMarkdown(markdown).content);

/** Puts `text` at the caret, as typed. */
export function insertText(editor: Editor | undefined, text: string): Inserted {
  if (!canWrite(editor) || text === '') return 'not-writable';
  const line: DocNode = { type: 'paragraph', content: [{ type: 'text', text }] };
  if (updateBytesOf(editor.schema, [line]) > BODY_UPDATE_BYTES) return 'too-large';
  const done = dispatchIsolatedHistory(editor.view, (state) => {
    const { from, to } = state.selection;
    const tr = state.tr.insertText(text, from, to);
    selectionToInsertionEnd(tr, tr.steps.length - 1, -1);
    return tr;
  });
  return done ? 'inserted' : 'not-writable';
}
