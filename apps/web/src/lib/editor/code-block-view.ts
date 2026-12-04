/**
 * A code block in the editor: the block's text in `<pre><code>`, as stored
 * (`renderHTML` of the extension), under a bar with the button that names
 * and changes its language and the button that copies its text. The bar is
 * no part of the document or of the text; what is pressed or typed in it is
 * not the editor's. The colours and the numbers of the lines are
 * decorations (code-highlight.ts).
 *
 * A diagram is another view (diagram-block.ts).
 */
import type { Node as DocumentNode } from '@tiptap/pm/model';
import { TextSelection } from '@tiptap/pm/state';
import type { EditorView, NodeView, ViewMutationRecord } from '@tiptap/pm/view';

import { m } from '$lib/i18n/paraglide/messages.js';

import { dispatchIsolatedHistory } from './body-tidy.ts';
import { contentWasSplit } from './browser-edits.ts';
import './code-block.css';
import { copyControls, type CopyControls } from './code-copy.ts';
import { CODE_COPY_TEXTS } from './code-copy-texts.ts';
import { LanguagePicker } from './code-language-picker.ts';
import { tidyLanguageOf } from './code-languages.ts';
import { lineCount, lineDigits } from './code-lines.ts';
import type { TidyResult } from './code-tidy-types.ts';
import {
  codeBar,
  codeFrame,
  codeTidyButton,
  lineColumn,
  numberColumn,
  numberedInColumn,
} from './code-paint.ts';
import { DIAGRAM_LANGUAGE } from './schema.ts';

/** The controls of a code block's bar, which the focus may be on: the editor takes no typing then. */
export const CODE_CONTROLS = 'button.doc-code-language, button.doc-code-tidy, button.doc-code-copy';

const TIDY_STATUS_FOR = 2500;
const TIDY_ERROR_FOR = 6000;

const storedLanguage = (node: DocumentNode): string | null =>
  typeof node.attrs.language === 'string' ? node.attrs.language : null;

const isViewEditable = (view: EditorView): boolean => !view.isDestroyed && view.editable;

/** The code blocks of each editor, to be told when it turns read-only or editable. */
const blocksOf = new WeakMap<EditorView, Set<CodeBlockView>>();

let tidyPreloadLoader: () => Promise<unknown> = () => import('./code-tidy.ts');
let tidyPreloaded = false;

/** Replaces the `code-tidy.ts` intent-prefetch loader for unit tests; pass `undefined` to restore. */
export function setTidyPreloadForTests(loader?: () => Promise<unknown>): void {
  tidyPreloadLoader = loader ?? (() => import('./code-tidy.ts'));
  tidyPreloaded = false;
}

/** Tells the code blocks of an editor that it turned editable or read-only. */
export function codeBlocksEditable(view: EditorView): void {
  for (const block of blocksOf.get(view) ?? []) block.editable(view.editable);
}

export class CodeBlockView implements NodeView {
  readonly dom: HTMLElement;
  readonly contentDOM: HTMLElement;
  readonly #view: EditorView;
  readonly #getPos: () => number | undefined;
  readonly #bar: HTMLElement;
  readonly #picker: LanguagePicker;
  readonly #tidy: HTMLButtonElement;
  readonly #copy: CopyControls;
  /** The numbers of a long block's lines, beside its text (code-paint.ts). */
  readonly #column: HTMLElement;
  #lines = 0;
  #node: DocumentNode;
  #editable: boolean;
  #formatting = false;
  #tidyTurn = 0;
  #tidyAbort: AbortController | undefined;
  #destroyed = false;

  constructor(node: DocumentNode, view: EditorView, getPos: () => number | undefined) {
    const page = view.dom.ownerDocument;
    this.#node = node;
    this.#view = view;
    this.#getPos = getPos;
    this.#editable = view.editable;
    const pre = page.createElement('pre');
    this.contentDOM = page.createElement('code');
    pre.append(this.contentDOM);
    this.#picker = new LanguagePicker(page, storedLanguage(node), {
      editable: () => view.editable,
      choose: (language) => {
        this.#choose(language);
      },
    });
    this.#tidy = codeTidyButton(page, m.editor_code_tidy(), m.editor_code_tidy_label());
    const warmTidy = (): void => {
      this.#warmTidy();
    };
    this.#tidy.addEventListener('pointerenter', warmTidy);
    this.#tidy.addEventListener('focusin', warmTidy);
    this.#tidy.addEventListener('click', (event) => {
      event.preventDefault();
      void this.#format();
    });
    this.#copy = copyControls(page, {
      texts: CODE_COPY_TEXTS,
      text: () => this.#node.textContent,
      select: () => {
        this.#selectText();
      },
    });
    this.#bar = codeBar(
      page,
      this.#picker.element,
      this.#copy.status,
      this.#tidy,
      this.#copy.button,
    );
    this.dom = codeFrame(page, this.#bar, pre);
    this.#column = lineColumn(page);
    this.dom.append(this.#column);
    this.#draw(node);
    this.editable(view.editable);
    const known = blocksOf.get(view) ?? new Set<CodeBlockView>();
    blocksOf.set(view, known.add(this));
  }

  /** Brings the parts that are not text in step with the block. */
  #draw(node: DocumentNode): void {
    const language = storedLanguage(node);
    if (language) this.contentDOM.setAttribute('class', `language-${language}`);
    else this.contentDOM.removeAttribute('class');
    this.#picker.set(language);
    this.#syncTidy(language);
    const lines = lineCount(node.textContent);
    this.dom.setAttribute('data-line-digits', String(lineDigits(lines)));
    // Numbered in one column, while numbers are shown: its lines do not wrap (code-block.css).
    const long = numberedInColumn(lines, node.textContent.length);
    this.dom.toggleAttribute('data-long', long);
    const numbered = long ? lines : 0;
    if (numbered !== this.#lines) numberColumn(this.#column, numbered);
    this.#lines = numbered;
  }

  /** Shows the Format button only when the editor is editable and the language is supported. */
  #syncTidy(language: string | null): void {
    this.#tidy.hidden = !this.#editable || tidyLanguageOf(language) === undefined;
  }

  /**
   * Quietly preloads the light `code-tidy.ts` wrapper on pointer/focus intent
   * when editable and visible; the WASM worker itself still boots only on click.
   */
  #warmTidy(): void {
    if (!this.#editable || this.#tidy.hidden || this.#destroyed || tidyPreloaded) return;
    tidyPreloaded = true;
    void tidyPreloadLoader().catch(() => undefined);
  }

  /** Cancels any pending tidy job for this block so stale requests do not spin in the queue. */
  #abortTidy(): void {
    this.#tidyAbort?.abort();
    this.#tidyAbort = undefined;
  }

  /** The editor turned editable or read-only: the language and Format controls follow. */
  editable(editable: boolean): void {
    this.#editable = editable;
    if (!editable) {
      this.#tidyTurn += 1;
      this.#abortTidy();
    }
    this.dom.toggleAttribute('data-readonly', !editable);
    this.#picker.enable(editable);
    this.#syncTidy(storedLanguage(this.#node));
  }

  async #format(): Promise<void> {
    if (this.#formatting || !isViewEditable(this.#view)) return;
    const expectedNode = this.#node;
    const expectedLanguage = storedLanguage(expectedNode);
    if (tidyLanguageOf(expectedLanguage) === undefined) return;
    const expectedText = expectedNode.textContent;
    const turn = (this.#tidyTurn += 1);
    this.#abortTidy();
    const controller = new AbortController();
    this.#tidyAbort = controller;

    this.#formatting = true;
    this.#tidy.setAttribute('aria-busy', 'true');
    this.#tidy.setAttribute('aria-disabled', 'true');
    try {
      let result: TidyResult;
      try {
        const { formatCode } = await import('./code-tidy.ts');
        result = await formatCode(expectedLanguage, expectedText, { signal: controller.signal });
      } catch {
        if (!this.#destroyed && turn === this.#tidyTurn && isViewEditable(this.#view)) {
          this.#copy.say(m.editor_code_tidy_failed(), TIDY_ERROR_FOR);
        }
        return;
      }
      if (this.#destroyed || turn !== this.#tidyTurn || !isViewEditable(this.#view)) {
        return;
      }
      const pos = this.#getPos();
      if (pos === undefined) return;
      const current = this.#view.state.doc.nodeAt(pos);
      if (
        current !== expectedNode ||
        current.type !== expectedNode.type ||
        storedLanguage(current) !== expectedLanguage ||
        current.textContent !== expectedText
      ) {
        return;
      }
      if (!result.ok) {
        if (result.reason === 'syntax') {
          const message =
            result.line !== undefined && result.column !== undefined
              ? m.editor_code_tidy_syntax_loc({ line: result.line, column: result.column })
              : m.editor_code_tidy_syntax();
          this.#copy.say(message, TIDY_ERROR_FOR);
        } else if (result.reason === 'timeout') {
          this.#copy.say(m.editor_code_tidy_timeout(), TIDY_ERROR_FOR);
        } else {
          this.#copy.say(m.editor_code_tidy_failed(), TIDY_ERROR_FOR);
        }
        return;
      }
      if (result.text === expectedText) {
        this.#copy.say(m.editor_code_tidy_unchanged(), TIDY_STATUS_FOR);
        return;
      }
      const from = pos + 1;
      const to = pos + 1 + current.content.size;
      const formatted = result.text;
      if (
        dispatchIsolatedHistory(this.#view, (state) => {
          const live = state.doc.nodeAt(pos);
          if (live !== expectedNode) return null;
          return formatted === ''
            ? state.tr.delete(from, to)
            : state.tr.replaceWith(from, to, state.schema.text(formatted));
        })
      ) {
        this.#copy.say(m.editor_code_tidy_done(), TIDY_STATUS_FOR);
      }
    } finally {
      if (this.#tidyAbort === controller) this.#tidyAbort = undefined;
      this.#formatting = false;
      this.#tidy.removeAttribute('aria-busy');
      this.#tidy.removeAttribute('aria-disabled');
    }
  }

  #choose(language: string | null): void {
    const pos = this.#getPos();
    if (pos === undefined || this.#view.state.doc.nodeAt(pos) !== this.#node) return;
    this.#view.dispatch(this.#view.state.tr.setNodeAttribute(pos, 'language', language));
  }

  /** Selects the block's text: what the browser copies, or the reader does with the keys. */
  #selectText(): void {
    const pos = this.#getPos();
    if (pos === undefined) return;
    const { state } = this.#view;
    const end = pos + 1 + this.#node.content.size;
    this.#view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, pos + 1, end)));
    this.#view.focus();
  }

  update(node: DocumentNode): boolean {
    if (node.type !== this.#node.type || node.attrs.language === DIAGRAM_LANGUAGE) return false;
    if (node.attrs.language !== this.#node.attrs.language || node.content !== this.#node.content) {
      this.#tidyTurn += 1;
      this.#abortTidy();
      this.#draw(node);
    }
    this.#node = node;
    return true;
  }

  /** What is pressed or typed in the bar is the bar's. */
  stopEvent(event: Event): boolean {
    return event.target instanceof Node && this.#bar.contains(event.target);
  }

  ignoreMutation(mutation: ViewMutationRecord): boolean {
    // The focus in the list's field is no selection of the text.
    if (mutation.type === 'selection') return this.#bar.contains(mutation.target);
    if (contentWasSplit(mutation, this.contentDOM)) return false;
    return !this.contentDOM.contains(mutation.target);
  }

  destroy(): void {
    this.#destroyed = true;
    this.#tidyTurn += 1;
    this.#abortTidy();
    this.#picker.destroy();
    this.#copy.destroy();
    blocksOf.get(this.#view)?.delete(this);
  }
}
