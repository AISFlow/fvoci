/**
 * A text in Markdown put at the end of a body that is being edited: the AI
 * assistant's suggestion, taken. It is read as Markdown is when it is pasted
 * (`readMarkdown`): its tasks are tasks, its headings headings, a date a date. It is the reader's
 * own change, made in the body's editor: it goes to the others in the room as
 * typing does, and the editor's undo takes it back.
 */
import type { Editor } from '@tiptap/core';
import { Fragment } from '@tiptap/pm/model';

import { readMarkdown } from './markdown-paste.ts';

/** Puts `markdown` at the end of the body; false where the body takes no change now. */
export function appendMarkdown(editor: Editor, markdown: string): boolean {
  if (editor.isDestroyed || !editor.isEditable) return false;
  const { content } = readMarkdown(markdown);
  if (content.length === 0) return false;
  const nodes = content.map((node) => editor.schema.nodeFromJSON(node));
  const end = editor.state.doc.content.size;
  return editor.chain().insertContentAt(end, Fragment.fromArray(nodes)).run();
}
