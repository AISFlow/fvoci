/**
 * Reading and updating the `alt` description of a selected image block in the
 * body editor (`FileImage`, `extensions.ts`).
 *
 * Updates dispatch a standard ProseMirror `setNodeMarkup` transaction while
 * keeping `NodeSelection` on the target image, so both standalone `onChange`
 * callers and collaborative Yjs rooms (`CheckedCollaboration`) receive the new
 * `alt` attribute and empty descriptions normalize to `null` (`toStoredDoc`).
 */
import type { Editor } from '@tiptap/core';
import { NodeSelection } from '@tiptap/pm/state';

/** Maximum UTF-16 length of `image.attrs.alt` allowed by `schema.ts`. */
export const MAX_IMAGE_ALT = 1000;

export interface SelectedImageTarget {
  readonly pos: number;
  readonly fileId: string;
  readonly alt: string;
}

/** Position, `fileId`, and current `alt` text of the selected image node, if an image is selected. */
export function selectedImageOf(editor: Editor): SelectedImageTarget | undefined {
  const { selection } = editor.state;
  if (!(selection instanceof NodeSelection) || selection.node.type.name !== 'image') {
    return undefined;
  }
  const rawAlt: unknown = selection.node.attrs.alt;
  const rawFileId: unknown = selection.node.attrs.fileId;
  return {
    pos: selection.from,
    fileId: typeof rawFileId === 'string' ? rawFileId : '',
    alt: typeof rawAlt === 'string' ? rawAlt : '',
  };
}

/** Whether the document node at `pos` is still the same image (`fileId`). */
export function isImageTargetAt(editor: Editor, pos: number, fileId: string): boolean {
  const node = editor.state.doc.nodeAt(pos);
  if (node?.type.name !== 'image') return false;
  const currentId: unknown = node.attrs.fileId;
  return (typeof currentId === 'string' ? currentId : '') === fileId;
}

function clipAlt(raw: string): string {
  if (raw.length <= MAX_IMAGE_ALT) return raw;
  const last = raw.charCodeAt(MAX_IMAGE_ALT - 1);
  const end = last >= 0xd800 && last <= 0xdbff ? MAX_IMAGE_ALT - 1 : MAX_IMAGE_ALT;
  return raw.slice(0, end);
}

/**
 * Sets or clears `alt` on the image node at `pos` matching `fileId`, preserving
 * its `NodeSelection`. If a remote collaborator removed or replaced the image,
 * returns `false` without altering any adjacent image.
 */
export function setImageAltAt(editor: Editor, pos: number, fileId: string, value: string): boolean {
  if (!editor.isEditable || !isImageTargetAt(editor, pos, fileId)) return false;
  const node = editor.state.doc.nodeAt(pos);
  if (node?.type.name !== 'image') return false;
  const cleaned = clipAlt(value.replaceAll('\u0000', '').trim());
  const nextAlt = cleaned === '' ? null : cleaned;
  const currentAlt = typeof node.attrs.alt === 'string' ? node.attrs.alt : null;
  if (nextAlt === currentAlt) return true;
  const tr = editor.state.tr.setNodeMarkup(pos, undefined, {
    ...node.attrs,
    alt: nextAlt,
  });
  editor.view.dispatch(tr.setSelection(NodeSelection.create(tr.doc, pos)));
  return true;
}

/** Sets or clears `alt` on the currently selected image node. */
export function setImageAlt(editor: Editor, value: string): boolean {
  const selected = selectedImageOf(editor);
  if (!selected) return false;
  return setImageAltAt(editor, selected.pos, selected.fileId, value);
}
