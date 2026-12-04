/**
 * The files the document studio edits, told by the extension of their names:
 * Word and Hangul documents (`.docx`, `.hwpx`), edited paragraph by paragraph,
 * and text (`.md`, `.markdown`, `.txt`), edited as text. Whether a Word or
 * Hangul file is one is decided again by its bytes when the studio opens it.
 * A Hangul document is not offered where the server opens none (`hangul.ts`).
 *
 * What the studio keeps on this browser starts with `STUDIO_KEYS`, so that
 * signing out forgets all of it at once (app/last-workspace.ts: its tabs with
 * `forgetUnscoped`, its drafts with `forgetStudioDrafts`).
 */

import { isHangulName } from './hangul.ts';

export type StudioKind = 'package' | 'text';

const KINDS: Readonly<Record<string, StudioKind>> = {
  '.docx': 'package',
  '.hwpx': 'package',
  '.md': 'text',
  '.markdown': 'text',
  '.txt': 'text',
};

/** How the studio edits a file by this name; undefined for one it does not. */
export function studioKindOf(name: string): StudioKind | undefined {
  const extension = /\.[^./\\]+$/.exec(name)?.[0]?.toLowerCase() ?? '';
  return KINDS[extension];
}

/** Whether the studio is offered for a file by this name, given whether Hangul documents are opened. */
export function studioOffers(name: string, hangul: boolean): boolean {
  return studioKindOf(name) !== undefined && (hangul || !isHangulName(name));
}

/** Whether a text file by this name is Markdown, shown as such beside the text. */
export function isMarkdownName(name: string): boolean {
  return /\.(?:md|markdown)$/i.test(name);
}

/** The start of every key the studio keeps in `localStorage` or `sessionStorage`. */
export const STUDIO_KEYS = 'fvoci:studio-';
