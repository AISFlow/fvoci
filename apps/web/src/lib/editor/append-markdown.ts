/**
 * A text in Markdown put at the end of a body that is being edited: the AI
 * assistant's suggestion, taken. It is read as Markdown is when it is pasted
 * (`readMarkdown`): its tasks are tasks, its headings headings, a date a date. It is the reader's
 * own change, made in the body's editor: it goes to the others in the room as
 * typing does, and the editor's undo takes it back.
 */
import type { Editor } from '@tiptap/core';
import { closeHistory } from '@tiptap/pm/history';
import { Fragment } from '@tiptap/pm/model';

import { readMarkdown } from './markdown-paste.ts';

/** Puts `markdown` at the end of the body in its own undo step; false where the body takes no change now. */
export function appendMarkdown(editor: Editor, markdown: string): boolean {
  if (editor.isDestroyed || !editor.isEditable) return false;
  const { content } = readMarkdown(markdown);
  if (content.length === 0) return false;
  const fragment = Fragment.fromArray(content.map((node) => editor.schema.nodeFromJSON(node)));
  const isolated = editor.storage.bodyTidy?.runIsolated;
  if (isolated) {
    return isolated((state) => state.tr.insert(state.doc.content.size, fragment));
  }
  const { view } = editor;
  view.dispatch(closeHistory(view.state.tr));
  const ok = editor.chain().insertContentAt(view.state.doc.content.size, fragment).run();
  if (ok) view.dispatch(closeHistory(view.state.tr));
  return ok;
}
