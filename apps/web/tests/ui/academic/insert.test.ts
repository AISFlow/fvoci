/**
 * What the studio puts into a shared body (insert.ts): measured as the room
 * would be sent it, and refused near the room's limit before anything
 * changes; a step of the shared undo of its own, apart from what is typed
 * just before and after; and put where `insertContentAt` put it, the caret
 * after it.
 */
import { Editor } from '@tiptap/core';
import { Fragment } from '@tiptap/pm/model';
import { TextSelection } from '@tiptap/pm/state';
import { afterEach, describe, expect, it } from 'vitest';
import * as Y from 'yjs';

import { BODY_FIELD } from '$lib/editor/body-editor.ts';
import { CheckedCollaboration } from '$lib/editor/content-check.ts';
import { bodyExtensions } from '$lib/editor/extensions.ts';
import { readMarkdown } from '$lib/editor/markdown-paste.ts';
import type { DocNode } from '$lib/editor/schema.ts';
import { tableMarkdown } from '$lib/features/academic/export/markdown.ts';
import {
  BODY_UPDATE_BYTES,
  fitsInBody,
  insertBlocks,
  insertText,
  updateBytesOf,
} from '$lib/features/academic/insert.ts';
import { cell, type AcademicTable } from '$lib/features/academic/table/model.ts';
import { ROOM_LIMITS } from '$lib/logic/doc-room-waits.ts';

const editors: Editor[] = [];

afterEach(() => {
  for (const made of editors.splice(0)) made.destroy();
});

const line = (text?: string): DocNode =>
  text ? { type: 'paragraph', content: [{ type: 'text', text }] } : { type: 'paragraph' };

/** A client that has written `clock` characters before; its id is random (one to five bytes in an update) without `client`. */
interface Writer {
  client?: number;
  clock?: number;
  /** The body, "Before / (empty) / After" when not given. */
  body?: DocNode[];
  /** Where the caret is, the empty line when not given. */
  caret?: number;
}

/**
 * An editor of a shared body, "Before / (empty) / After" with the caret on
 * the empty line unless given, written by `writer`, and the sizes of the
 * updates it sends.
 */
function shared({ client, clock = 0, body, caret = 9 }: Writer = {}): {
  editor: Editor;
  updates: number[];
} {
  const doc = new Y.Doc();
  if (client !== undefined) doc.clientID = client;
  const editor = new Editor({
    element: document.createElement('div'),
    extensions: [
      CheckedCollaboration.configure({ document: doc, field: BODY_FIELD }),
      ...bodyExtensions({ history: false }),
    ],
  });
  editors.push(editor);
  const content = body ?? [line('Before'), line(), line('After')];
  editor.commands.setContent({ type: 'doc', content });
  if (clock > 0) doc.getText('elsewhere').insert(0, 'x'.repeat(clock));
  editor.commands.setTextSelection(caret);
  const updates: number[] = [];
  doc.on('update', (update: Uint8Array) => updates.push(update.length));
  return { editor, updates };
}

/** Clocks written in one or two, three, and four bytes. */
const CLOCKS = [0, 20_000, 2 ** 21];

/** A descriptive table of `variables` rows as the studio writes one: a name, N and seven statistics. */
function descriptive(variables: number): AcademicTable {
  const statistics = ['N', 'Mean', 'SD', 'Min', 'P25', 'Median', 'P75', 'Max'];
  return {
    caption: 'Table 1. Descriptive statistics',
    head: [[cell('Variable'), ...statistics.map((name) => cell(name))]],
    body: Array.from({ length: variables }, (_, row) => [
      cell(`variable_${row}`),
      cell('40'),
      ...Array.from({ length: 7 }, (__, at) => cell((row * 1.2345 - at * 0.731).toFixed(3))),
    ]),
    align: Array.from({ length: 9 }, (_, at) => (at === 0 ? 'left' : 'center')),
    notes: ['Winsorized at the 1st and 99th percentiles.'],
  };
}

const blocksOf = (table: AcademicTable): DocNode[] => readMarkdown(tableMarkdown(table)).content;

/** The most variables of a descriptive table whose blocks alone measure within the bound. */
function largestUnderBound(): number {
  let variables = 1;
  const schema = shared().editor.schema;
  while (updateBytesOf(schema, blocksOf(descriptive(variables + 1))) <= BODY_UPDATE_BYTES) {
    variables += 1;
  }
  return variables;
}

describe('what the studio puts into a shared body', () => {
  it('is measured as its room is sent it, at most, whatever its client and how much it wrote', () => {
    for (const variables of [10, 30]) {
      // Ids of one, two, three, four and five bytes.
      for (const client of [1, 0x3fff, 0x1f_ffff, 0xfff_ffff, 0xffff_ffff]) {
        for (const clock of CLOCKS) {
          const { editor, updates } = shared({ client, clock });
          const content = blocksOf(descriptive(variables));
          const measured = updateBytesOf(editor.schema, content);
          expect(insertBlocks(editor, content)).toBe('inserted');
          expect(updates).toHaveLength(1);
          const where = `${variables} variables, client ${client}, clock ${clock}`;
          // The empty line it replaces is all the change adds.
          expect(updates[0], where).toBeLessThanOrEqual(measured + 64);
          // Written by the longest id at a long clock, it is the update itself.
          if (client === 0xffff_ffff && clock === 2 ** 21) {
            expect(updates[0], where).toBeGreaterThan(measured - 64);
          }
        }
      }
    }
  });

  it('takes the largest table under the bound, and the room takes it from a writer who wrote much', () => {
    const variables = largestUnderBound();
    expect(variables).toBeGreaterThan(40);
    for (const clock of CLOCKS) {
      const { editor, updates } = shared({ client: 0xffff_ffff, clock });
      expect(insertBlocks(editor, blocksOf(descriptive(variables)))).toBe('inserted');
      expect(updates[0], `clock ${clock}`).toBeLessThanOrEqual(ROOM_LIMITS.updateBytes);
    }
  });

  it('refuses a table inside the grid that the room would take back, before anything changes', () => {
    for (const variables of [90, 120]) {
      const table = descriptive(variables);
      expect(fitsInBody(table)).toBe(true);
      const { editor, updates } = shared();
      const before = editor.getJSON();
      expect(insertBlocks(editor, blocksOf(table))).toBe('too-large');
      expect(updates).toEqual([]);
      expect(editor.getJSON()).toEqual(before);
    }
    const { editor } = shared();
    expect(insertText(editor, 'x'.repeat(ROOM_LIMITS.updateBytes))).toBe('too-large');
  });

  describe('in the middle of a paragraph, whose rest it moves into a paragraph of its own', () => {
    /** 18 KiB of text after the caret: the room is sent it again with the blocks. */
    const tail = 'and the rest of the line. '.repeat(18 * 40).slice(0, 18 * 1024);
    const body = (): DocNode[] => [line('Before'), line(`abc${tail}`), line('After')];
    /** After "abc" in the second line. */
    const caret = 1 + 'Before'.length + 1 + 1 + 3;

    it('refuses a table the bound takes alone but not with the rest of the line, before anything changes', () => {
      const variables = largestUnderBound();
      for (const clock of CLOCKS) {
        const { editor, updates } = shared({ client: 0xffff_ffff, clock, body: body(), caret });
        const before = editor.getJSON();
        expect(insertBlocks(editor, blocksOf(descriptive(variables))), `clock ${clock}`).toBe(
          'too-large',
        );
        expect(updates).toEqual([]);
        expect(editor.getJSON()).toEqual(before);
        expect(editor.state.doc.child(1).textContent).toBe(`abc${tail}`);
      }
    });

    it('takes a small table, keeps the rest of the line whole, and the room takes the update', () => {
      for (const clock of CLOCKS) {
        const { editor, updates } = shared({ client: 0xffff_ffff, clock, body: body(), caret });
        expect(insertBlocks(editor, blocksOf(descriptive(3))), `clock ${clock}`).toBe('inserted');
        expect(updates).toHaveLength(1);
        expect(updates[0]).toBeLessThanOrEqual(ROOM_LIMITS.updateBytes);
        const { doc } = editor.state;
        expect(doc.child(1).textContent).toBe('abc');
        expect(doc.content.toJSON()).toContainEqual(expect.objectContaining({ type: 'table' }));
        expect(doc.child(doc.childCount - 2).textContent).toBe(tail);
        expect(doc.lastChild?.textContent).toBe('After');
      }
    });

    it('is measured with the rest of a list it splits to the top of the body', () => {
      const items = Array.from({ length: 40 }, (_, at) => ({
        type: 'listItem',
        content: [line(at === 0 ? `abc${tail.slice(0, 2048)}` : tail.slice(0, 512))],
      }));
      const list: DocNode = { type: 'bulletList', content: items };
      const variables = largestUnderBound();
      const { editor, updates } = shared({ client: 0xffff_ffff, body: [list], caret: 3 + 3 });
      expect(insertBlocks(editor, blocksOf(descriptive(variables)))).toBe('too-large');
      expect(updates).toEqual([]);
      expect(insertBlocks(editor, blocksOf(descriptive(3)))).toBe('inserted');
      expect(updates[0]).toBeLessThanOrEqual(ROOM_LIMITS.updateBytes);
    });

    it('does not count a line it does not split: at the end of a long one, the largest table goes in', () => {
      const variables = largestUnderBound();
      for (const clock of CLOCKS) {
        const end = caret + tail.length;
        const { editor, updates } = shared({
          client: 0xffff_ffff,
          clock,
          body: body(),
          caret: end,
        });
        expect(insertBlocks(editor, blocksOf(descriptive(variables))), `clock ${clock}`).toBe(
          'inserted',
        );
        expect(updates[0], `clock ${clock}`).toBeLessThanOrEqual(ROOM_LIMITS.updateBytes);
        expect(editor.state.doc.child(1).textContent).toBe(`abc${tail}`);
      }
    });
  });

  it('is a step of the shared undo of its own, apart from typing just before and after', () => {
    const { editor } = shared();
    const type = (text: string) => {
      editor.view.dispatch(editor.state.tr.insertText(text));
    };
    type('x');
    expect(insertBlocks(editor, blocksOf(descriptive(2)))).toBe('inserted');
    type('y');
    expect(editor.getText()).toContain('variable_1');
    expect(editor.commands.undo()).toBe(true);
    expect(editor.getText()).not.toContain('y');
    expect(editor.getText()).toContain('variable_1');
    expect(editor.commands.undo()).toBe(true);
    expect(editor.getText()).not.toContain('variable_1');
    expect(editor.getText()).toContain('x');
    // A citation as well.
    expect(insertText(editor, '(Kim, 2025)')).toBe('inserted');
    type('.');
    expect(editor.commands.undo()).toBe(true);
    expect(editor.getText()).toContain('(Kim, 2025)');
    expect(editor.commands.undo()).toBe(true);
    expect(editor.getText()).not.toContain('Kim');
    expect(editor.getText()).toContain('x');
  });
});

describe('where it goes', () => {
  /** An editor of "Before / (empty) / After" without a shared document, the caret at `position`. */
  function local(position: number): Editor {
    const editor = new Editor({
      element: document.createElement('div'),
      extensions: bodyExtensions(),
      content: { type: 'doc', content: [line('Before'), line(), line('After')] },
    });
    editors.push(editor);
    editor.view.dispatch(
      editor.state.tr.setSelection(TextSelection.create(editor.state.doc, position)),
    );
    return editor;
  }

  it('is where insertContentAt put it, the caret after it: on an empty line, in a line, at its start or end', () => {
    const content = blocksOf(descriptive(2));
    // The empty line, inside "Before", at the start of "After", at its end.
    for (const position of [9, 4, 11, 16]) {
      const ours = local(position);
      const theirs = local(position);
      expect(insertBlocks(ours, content)).toBe('inserted');
      const { $from, to } = theirs.state.selection;
      const empty = $from.parent.isTextblock && $from.parent.content.size === 0;
      const range = empty ? { from: $from.before(), to: $from.after() } : { from: to, to };
      const fragment = Fragment.fromArray(content.map((node) => theirs.schema.nodeFromJSON(node)));
      theirs.chain().insertContentAt(range, fragment).run();
      expect(ours.getJSON(), `at ${position}`).toEqual(theirs.getJSON());
      expect(ours.state.selection.from, `at ${position}`).toBe(theirs.state.selection.from);
    }
  });
});
