/**
 * Non-destructive whole-document tidying for `BodyEditor`:
 *
 * 1. Formats every supported code block via the lazy `tidyrs-wasm` worker
 *    (skipping blocks with syntax errors and reporting how many were skipped).
 * 2. Strips trailing ASCII spaces and tabs at line ends inside normal text
 *    blocks (`paragraph`, `heading`, `detailsSummary`, before `hardBreak` and
 *    at block end), leaving code blocks and inline `code`-marked text alone.
 * 3. Collapses runs of 3 or more consecutive empty paragraphs inside any block
 *    container down to 1 empty paragraph.
 *
 * All edits are applied in a single ProseMirror transaction so one `Cmd+Z` /
 * `Ctrl+Z` restores the entire document, and if the document changed while
 * async code formatting was in flight the pass aborts safely without clobbering
 * concurrent edits.
 */
import { Extension, type Editor } from '@tiptap/core';
import { closeHistory } from '@tiptap/pm/history';
import type { Node as DocumentNode } from '@tiptap/pm/model';
import { Plugin, PluginKey, type EditorState, type Transaction } from '@tiptap/pm/state';
import type { EditorView } from '@tiptap/pm/view';
import { yUndoPluginKey } from '@tiptap/y-tiptap';

import { m } from '$lib/i18n/paraglide/messages.js';
import { isComposing, isLetterKey, primaryModifier } from '$lib/keys.ts';

import { tidyLanguageOf } from './code-languages.ts';
import type { TidyResult } from './code-tidy-types.ts';
import { DIAGRAM_LANGUAGE } from './schema.ts';

export interface BodyTidyOptions {
  /** Announces the outcome of a tidy run in the editor's polite status region. */
  onStatus?: (message: string) => void;
}

export interface BodyTidyStorage {
  /** Starts tidying the document; returns false when read-only or already running. */
  tidy: () => boolean;
  /** Whether tidying is currently in progress. */
  busy: () => boolean;
  /** Dispatches a single edit in its own ProseMirror and Yjs undo step. */
  runIsolated: (build: (state: EditorState) => Transaction | null) => boolean;
}

declare module '@tiptap/core' {
  interface Storage {
    bodyTidy?: BodyTidyStorage;
  }
}

/** A single disjoint document edit computed against a snapshot of `doc`. */
export type TidyEdit =
  | { kind: 'delete'; from: number; to: number }
  | { kind: 'replaceText'; from: number; to: number; text: string };

/** Summary of one whole-document tidy pass. */
export interface BodyTidyReport {
  outcome: 'tidied' | 'unchanged' | 'changed' | 'readonly';
  changed: boolean;
  skippedCodeBlocks: number;
}

interface CodeBlockTarget {
  pos: number;
  from: number;
  to: number;
  language: string;
  text: string;
}

const bodyTidyKey = new PluginKey<boolean>('bodyTidy');

/** Whether a transaction was produced by whole-document tidying. */
export const fromTidy = (tr: Transaction): boolean => tr.getMeta(bodyTidyKey) === true;

const TRAILING_SPACES = /[ \t]+$/;
const ONLY_SPACES = /^[ \t]+$/;

const hasCodeMark = (node: DocumentNode): boolean =>
  node.marks.some((mark) => mark.type.name === 'code');

/** Whether `node` is a paragraph that is already empty or holds only removable spaces/tabs. */
function isEmptyParagraph(node: DocumentNode): boolean {
  if (node.type.name !== 'paragraph') return false;
  for (let index = 0; index < node.childCount; index += 1) {
    const child = node.child(index);
    if (!child.isText || hasCodeMark(child) || !ONLY_SPACES.test(child.text ?? '')) {
      return false;
    }
  }
  return true;
}

/** Finds runs of 3+ consecutive empty paragraphs inside any container and keeps only the first. */
function collectEmptyParagraphEdits(
  doc: DocumentNode,
  edits: TidyEdit[],
  deletedParagraphs: Set<number>,
): void {
  const visitContainer = (container: DocumentNode, contentStart: number): void => {
    let offset = 0;
    const positions: number[] = [];
    for (let index = 0; index < container.childCount; index += 1) {
      positions.push(contentStart + offset);
      offset += container.child(index).nodeSize;
    }

    let index = 0;
    while (index < container.childCount) {
      const child = container.child(index);
      if (isEmptyParagraph(child)) {
        let end = index + 1;
        while (end < container.childCount && isEmptyParagraph(container.child(end))) {
          end += 1;
        }
        if (end - index >= 3) {
          const firstDeleted = positions[index + 1];
          const lastIndex = end - 1;
          const lastStart = positions[lastIndex];
          const lastNode = container.child(lastIndex);
          if (firstDeleted !== undefined && lastStart !== undefined) {
            edits.push({ kind: 'delete', from: firstDeleted, to: lastStart + lastNode.nodeSize });
            for (let drop = index + 1; drop < end; drop += 1) {
              const dropPos = positions[drop];
              if (dropPos !== undefined) deletedParagraphs.add(dropPos);
            }
          }
        }
        index = end;
        continue;
      }
      if (!child.isTextblock && !child.isLeaf) {
        const childPos = positions[index];
        if (childPos !== undefined) visitContainer(child, childPos + 1);
      }
      index += 1;
    }
  };

  visitContainer(doc, 0);
}

/** Walks backwards from `limitIndex` inside a textblock to collect trailing space/tab deletions. */
function trimTrailingBefore(
  block: DocumentNode,
  childStarts: readonly number[],
  limitIndex: number,
  edits: TidyEdit[],
): void {
  for (let index = limitIndex - 1; index >= 0; index -= 1) {
    const child = block.child(index);
    if (!child.isText || hasCodeMark(child)) break;
    const value = child.text ?? '';
    const match = TRAILING_SPACES.exec(value);
    if (!match) break;
    const start = childStarts[index];
    if (start === undefined) break;
    const end = start + child.nodeSize;
    edits.push({ kind: 'delete', from: end - match[0].length, to: end });
    if (match[0].length < value.length) break;
  }
}

/** Collects trailing space/tab deletions for every non-code textblock not already scheduled for deletion. */
function collectTrailingWhitespaceEdits(
  doc: DocumentNode,
  deletedParagraphs: ReadonlySet<number>,
  edits: TidyEdit[],
): void {
  doc.descendants((node, pos) => {
    if (node.type.name === 'codeBlock') return false;
    if (deletedParagraphs.has(pos)) return false;
    if (!node.isTextblock) return true;
    if (node.type.spec.code || node.childCount === 0) return false;

    const childStarts: number[] = [];
    let offset = pos + 1;
    for (let index = 0; index < node.childCount; index += 1) {
      childStarts.push(offset);
      offset += node.child(index).nodeSize;
    }
    for (let index = 0; index < node.childCount; index += 1) {
      if (node.child(index).type.name === 'hardBreak') {
        trimTrailingBefore(node, childStarts, index, edits);
      }
    }
    trimTrailingBefore(node, childStarts, node.childCount, edits);
    return false;
  });
}

/** Lists all non-diagram code blocks whose language is supported by `tidyrs-wasm`. */
function collectCodeBlocks(doc: DocumentNode): CodeBlockTarget[] {
  const blocks: CodeBlockTarget[] = [];
  doc.descendants((node, pos) => {
    if (node.type.name === 'codeBlock') {
      const language = typeof node.attrs.language === 'string' ? node.attrs.language : null;
      if (language && language !== DIAGRAM_LANGUAGE && tidyLanguageOf(language) !== undefined) {
        const text = node.textContent;
        if (text !== '') {
          blocks.push({ pos, from: pos + 1, to: pos + 1 + node.content.size, language, text });
        }
      }
      return false;
    }
    return !node.isTextblock;
  });
  return blocks;
}

/**
 * Applies a set of pairwise-disjoint `edits` against `state.doc` in one single
 * ProseMirror transaction (back-to-front so earlier offsets never shift).
 */
export function applyTidyEdits(state: EditorState, edits: readonly TidyEdit[]): Transaction | null {
  if (edits.length === 0) return null;
  const ordered = [...edits].sort((a, b) => b.from - a.from || b.to - a.to);
  const tr = state.tr;
  let lastFrom = Number.POSITIVE_INFINITY;
  for (const edit of ordered) {
    if (edit.to > lastFrom) {
      throw new Error(`body-tidy: overlapping edit range [${edit.from}, ${edit.to}]`);
    }
    lastFrom = edit.from;
    if (edit.kind === 'delete' || edit.text === '') {
      tr.delete(edit.from, edit.to);
    } else {
      tr.replaceWith(edit.from, edit.to, state.schema.text(edit.text));
    }
  }
  return tr.docChanged ? tr.setMeta(bodyTidyKey, true) : null;
}

/** Formats the user-visible polite status text for a completed tidy report. */
export function tidyStatusMessage(report: BodyTidyReport): string {
  switch (report.outcome) {
    case 'tidied':
      return report.skippedCodeBlocks > 0
        ? m.editor_tidy_done_skipped({ count: report.skippedCodeBlocks })
        : m.editor_tidy_done();
    case 'unchanged':
      return report.skippedCodeBlocks > 0
        ? m.editor_tidy_unchanged_skipped({ count: report.skippedCodeBlocks })
        : m.editor_tidy_unchanged();
    case 'changed':
      return m.editor_tidy_changed();
    case 'readonly':
      return '';
  }
}

const isViewEditable = (view: EditorView): boolean => !view.isDestroyed && view.editable;

/**
 * Dispatches a formatting transaction in its own undo step for both
 * ProseMirror `history` (even within `newGroupDelay`) and Yjs `UndoManager`:
 * closes any preceding open group, dispatches the formatting transaction
 * marked with `closeHistory`, and closes Yjs capture before and after.
 */
export function dispatchIsolatedHistory(
  view: EditorView,
  build: (state: EditorState) => Transaction | null,
): boolean {
  const initial = build(view.state);
  if (!initial?.docChanged) return false;
  const yUndo = yUndoPluginKey.getState(view.state)?.undoManager;
  yUndo?.stopCapturing();
  view.dispatch(closeHistory(view.state.tr));
  const next = build(view.state);
  if (!next?.docChanged) return false;
  view.dispatch(closeHistory(next));
  view.dispatch(closeHistory(view.state.tr));
  yUndo?.stopCapturing();
  return true;
}

/**
 * Tidies the entire document in `view` and applies all edits as one undoable
 * transaction. Lazily loads `code-tidy.ts` (and its WASM worker) only when
 * the document contains at least one supported non-empty code block.
 */
export async function tidyDocument(
  view: EditorView,
  signal?: AbortSignal,
): Promise<BodyTidyReport> {
  if (!isViewEditable(view)) {
    return { outcome: 'readonly', changed: false, skippedCodeBlocks: 0 };
  }
  const startDoc = view.state.doc;
  const codeBlocks = collectCodeBlocks(startDoc);
  const edits: TidyEdit[] = [];
  let skippedCodeBlocks = 0;

  if (codeBlocks.length > 0) {
    let formatCode:
      | ((
          language: string | null,
          text: string,
          options?: { signal?: AbortSignal },
        ) => Promise<TidyResult>)
      | undefined;
    try {
      ({ formatCode } = await import('./code-tidy.ts'));
    } catch {
      skippedCodeBlocks += codeBlocks.length;
    }
    if (formatCode) {
      for (const block of codeBlocks) {
        if (!isViewEditable(view)) {
          return { outcome: 'readonly', changed: false, skippedCodeBlocks };
        }
        if (signal?.aborted || view.state.doc !== startDoc) {
          return { outcome: 'changed', changed: false, skippedCodeBlocks };
        }
        const result = await formatCode(block.language, block.text, { signal });
        if (signal?.aborted || view.state.doc !== startDoc) {
          return { outcome: 'changed', changed: false, skippedCodeBlocks };
        }
        if (!result.ok) {
          skippedCodeBlocks += 1;
          continue;
        }
        if (result.text !== block.text) {
          edits.push({ kind: 'replaceText', from: block.from, to: block.to, text: result.text });
        }
      }
    }
  }

  if (!isViewEditable(view)) {
    return { outcome: 'readonly', changed: false, skippedCodeBlocks };
  }
  if (signal?.aborted || view.state.doc !== startDoc) {
    return { outcome: 'changed', changed: false, skippedCodeBlocks };
  }

  const deletedParagraphs = new Set<number>();
  collectEmptyParagraphEdits(startDoc, edits, deletedParagraphs);
  collectTrailingWhitespaceEdits(startDoc, deletedParagraphs, edits);

  if (dispatchIsolatedHistory(view, (state) => applyTidyEdits(state, edits))) {
    return { outcome: 'tidied', changed: true, skippedCodeBlocks };
  }
  return { outcome: 'unchanged', changed: false, skippedCodeBlocks };
}

/** Runs tidying via `BodyTidy` storage when installed, falling back directly to `tidyDocument`. */
export function runEditorTidy(editor: Editor): boolean {
  if (!editor.isEditable) return false;
  if (editor.storage.bodyTidy) return editor.storage.bodyTidy.tidy();
  void tidyDocument(editor.view).catch(() => undefined);
  return true;
}

/** Whether a keyboard event is `Ctrl+Alt+F` / `⌥⌘F` (without Shift, AltGr, or IME composition). */
export function isTidyShortcut(event: KeyboardEvent, platform?: string): boolean {
  if (!primaryModifier(event, platform) || !event.altKey || event.shiftKey) return false;
  if (isComposing(event)) return false;
  if (typeof event.getModifierState === 'function' && event.getModifierState('AltGraph')) {
    return false;
  }
  return isLetterKey(event, 'f');
}

/** Tiptap extension wiring whole-document tidying, `Mod-Alt-F`, and status feedback. */
export const BodyTidy = Extension.create<BodyTidyOptions, BodyTidyStorage>({
  name: 'bodyTidy',

  addOptions() {
    return { onStatus: undefined };
  },

  addStorage() {
    return {
      tidy: () => false,
      busy: () => false,
      runIsolated: () => false,
    };
  },

  addProseMirrorPlugins() {
    const { editor, options, storage } = this;
    let running = false;
    let activeAbort: AbortController | undefined;

    const trigger = (): boolean => {
      const view = editor.view;
      if (running || view.isDestroyed || !view.editable) return false;
      running = true;
      const controller = new AbortController();
      activeAbort = controller;
      void tidyDocument(view, controller.signal)
        .then((report) => {
          if (view.isDestroyed) return;
          const message = tidyStatusMessage(report);
          if (message) options.onStatus?.(message);
        })
        .catch(() => {
          if (!view.isDestroyed) options.onStatus?.(m.editor_code_tidy_failed());
        })
        .finally(() => {
          if (activeAbort === controller) activeAbort = undefined;
          running = false;
        });
      return true;
    };

    storage.tidy = trigger;
    storage.busy = () => running;
    storage.runIsolated = (build) =>
      isViewEditable(editor.view) ? dispatchIsolatedHistory(editor.view, build) : false;

    return [
      new Plugin<boolean>({
        key: bodyTidyKey,
        state: {
          init: () => false,
          apply: (tr, value) => {
            if (tr.docChanged && !fromTidy(tr)) activeAbort?.abort();
            return value;
          },
        },
        view: () => ({
          destroy: () => {
            activeAbort?.abort();
            activeAbort = undefined;
          },
        }),
        props: {
          handleKeyDown: (view, event) => {
            if (!view.editable || !isTidyShortcut(event)) return false;
            event.preventDefault();
            if (!event.repeat) trigger();
            return true;
          },
        },
      }),
    ];
  },
});
