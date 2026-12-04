/**
 * UI behavior of code-block `[Format]` and whole-document tidying in `BodyEditor`
 * (`code-block-view.ts`, `body-tidy.ts`, `BodyEditor.svelte`, `MobileEditorToolbar.svelte`):
 * button visibility by language & editability, polite live status announcements,
 * 1-step Undo, syntax-error preservation, mid-flight edit guard, Yjs collab,
 * `/tidy` slash entry, `Mod-Alt-F` shortcut, and mobile bar button.
 */
import type { Editor } from '@tiptap/core';
import { TextSelection } from '@tiptap/pm/state';
import { fireEvent, render } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as Y from 'yjs';

import { BODY_FIELD } from '$lib/editor/body-editor.ts';
import BodyEditor from '$lib/editor/BodyEditor.svelte';
import { useHighlighter } from '$lib/editor/code-highlighter.ts';
import { useTidyFormatter, type TidyFormatter } from '$lib/editor/code-tidy.ts';
import { formatCodeSync } from '$lib/editor/code-tidy-worker.ts';
import { toStoredDoc, type DocNode } from '$lib/editor/schema.ts';
import { m } from '$lib/i18n/paraglide/messages.js';

import { code, doc, paragraph, text } from '../support/body-docs.ts';

function inProcessFormatter(): TidyFormatter {
  return {
    ready: () => Promise.resolve(true),
    format: (lang, source) => Promise.resolve(formatCodeSync(lang, source)),
    stop: () => undefined,
  };
}

function editorIn(container: HTMLElement): Editor {
  const root = container.querySelector<HTMLElement & { editor?: Editor }>('.ProseMirror');
  if (!root?.editor) throw new Error('no editor in the component');
  return root.editor;
}

const stored = (editor: Editor): DocNode => toStoredDoc(editor.getJSON() as DocNode);

beforeEach(() => {
  // Keep code highlighter idle so tests stay focused and fast.
  useHighlighter({
    ready: () => Promise.resolve(false),
    highlight: () => Promise.resolve(null),
    stop: () => undefined,
  });
  useTidyFormatter(inProcessFormatter());
});

afterEach(() => {
  useHighlighter(undefined);
  useTidyFormatter(undefined);
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

describe('code block Format button', () => {
  it('shows only on editable supported languages, formats on click, undoes in 1 step, and reports unchanged', async () => {
    const { container, rerender } = render(BodyEditor, {
      doc: doc(code('json', '{"a":1,"b":2}'), code('python', 'x=1')),
    });
    const editor = editorIn(container);
    const buttons = [...container.querySelectorAll<HTMLButtonElement>('button.doc-code-tidy')];
    expect(buttons).toHaveLength(2);
    const [jsonBtn, pyBtn] = buttons;
    if (!jsonBtn || !pyBtn) throw new Error('missing format buttons');

    expect(jsonBtn.hidden).toBe(false);
    expect(jsonBtn.getAttribute('aria-label')).toBe('Format code');
    expect(pyBtn.hidden).toBe(true);

    // Click Format on JSON block.
    await fireEvent.click(jsonBtn);
    await vi.waitFor(() => {
      expect(stored(editor)).toEqual(
        doc(code('json', '{ "a": 1, "b": 2 }'), code('python', 'x=1')),
      );
    });
    const status = container.querySelector('.doc-code-status');
    expect(status?.getAttribute('role')).toBe('status');
    expect(status?.getAttribute('aria-live')).toBe('polite');
    expect(status?.textContent).toBe('Formatted code');

    // Click Format again -> reports already formatted without mutating.
    await fireEvent.click(jsonBtn);
    await vi.waitFor(() => {
      expect(status?.textContent).toBe('Already formatted');
    });

    // Single Undo restores original unformatted JSON.
    expect(editor.commands.undo()).toBe(true);
    expect(stored(editor)).toEqual(doc(code('json', '{"a":1,"b":2}'), code('python', 'x=1')));

    // Read-only hides the button; turning editable shows it again.
    await rerender({ editable: false });
    await vi.waitFor(() => {
      expect(jsonBtn.hidden).toBe(true);
    });
    await rerender({ editable: true });
    await vi.waitFor(() => {
      expect(jsonBtn.hidden).toBe(false);
      expect(pyBtn.hidden).toBe(true);
    });
  });

  it('preserves source and announces Syntax error (L:C) on invalid code', async () => {
    const broken = '{\n  "a": \n}';
    const { container } = render(BodyEditor, { doc: doc(code('json', broken)) });
    const editor = editorIn(container);
    const btn = container.querySelector<HTMLButtonElement>('button.doc-code-tidy');
    if (!btn) throw new Error('missing format button');

    await fireEvent.click(btn);
    await vi.waitFor(() => {
      expect(container.querySelector('.doc-code-status')?.textContent).toMatch(
        /^Syntax error \(\d+:\d+\)$/,
      );
    });
    expect(stored(editor)).toEqual(doc(code('json', broken)));
  });

  it('discards stale async format response if the block text changed in flight', async () => {
    let finish!: () => void;
    useTidyFormatter({
      ready: () => Promise.resolve(true),
      format: (lang, source) =>
        new Promise((resolve) => {
          finish = () => {
            resolve(formatCodeSync(lang, source));
          };
        }),
      stop: () => undefined,
    });

    const { container } = render(BodyEditor, { doc: doc(code('json', '{"a":1}')) });
    const editor = editorIn(container);
    const btn = container.querySelector<HTMLButtonElement>('button.doc-code-tidy');
    if (!btn) throw new Error('missing format button');

    await fireEvent.click(btn);
    await vi.waitFor(() => {
      expect(finish).toBeDefined();
      expect(btn.getAttribute('aria-busy')).toBe('true');
    });

    // User types into the block while formatting is still running.
    editor.view.dispatch(editor.state.tr.insertText(' ', 2));
    const edited = stored(editor);
    finish();

    await vi.waitFor(() => {
      expect(btn.hasAttribute('aria-busy')).toBe(false);
    });
    expect(stored(editor)).toEqual(edited);
  });

  it('formats code blocks cleanly on a shared Yjs document', async () => {
    const shared = new Y.Doc();
    const block = new Y.XmlElement('codeBlock');
    block.setAttribute('language', 'ts');
    block.insert(0, [new Y.XmlText('const  n:number=7')]);
    shared.getXmlFragment(BODY_FIELD).insert(0, [block]);

    const { container } = render(BodyEditor, { doc: null, collab: shared });
    const btn = container.querySelector<HTMLButtonElement>('button.doc-code-tidy');
    if (!btn) throw new Error('missing format button');

    await fireEvent.click(btn);
    await vi.waitFor(() => {
      expect(container.querySelector('pre > code')?.textContent).toBe('const n: number = 7;');
    });
  });

  it('hides Format on Svelte code blocks while formatting Vue code blocks cleanly', async () => {
    const svelteSource = '<button onclick={() => { if (a > b) count += 1; }}>Go</button>';
    const vueSource = '<template><div   class="a">{{ msg }}</div></template>';
    const { container } = render(BodyEditor, {
      doc: doc(code('svelte', svelteSource), code('vue', vueSource)),
    });
    const editor = editorIn(container);
    const buttons = [...container.querySelectorAll<HTMLButtonElement>('button.doc-code-tidy')];
    expect(buttons).toHaveLength(2);
    const [svelteBtn, vueBtn] = buttons;
    if (!svelteBtn || !vueBtn) throw new Error('missing format buttons');

    expect(svelteBtn.hidden).toBe(true);
    expect(vueBtn.hidden).toBe(false);

    await fireEvent.click(vueBtn);
    await vi.waitFor(() => {
      expect(stored(editor)).toEqual(
        doc(
          code('svelte', svelteSource),
          code('vue', '<template>\n  <div class="a">{{ msg }}</div>\n</template>'),
        ),
      );
    });
  });

  it('isolates code-block Format from immediate typing before and after in both solo ProseMirror and Yjs history', async () => {
    // 1. Solo ProseMirror history (within 500ms newGroupDelay).
    const { container, unmount } = render(BodyEditor, {
      doc: doc(paragraph(text('hi')), code('json', '{"a":1}')),
    });
    const editor = editorIn(container);
    const btn = container.querySelector<HTMLButtonElement>('button.doc-code-tidy');
    if (!btn) throw new Error('missing format button');

    editor.view.dispatch(editor.state.tr.insertText('!', 3));
    await fireEvent.click(btn);
    await vi.waitFor(() => {
      expect(stored(editor)).toEqual(doc(paragraph(text('hi!')), code('json', '{ "a": 1 }')));
    });
    editor.view.dispatch(editor.state.tr.insertText('?', 4));
    expect(stored(editor)).toEqual(doc(paragraph(text('hi!?')), code('json', '{ "a": 1 }')));

    expect(editor.commands.undo()).toBe(true);
    expect(stored(editor)).toEqual(doc(paragraph(text('hi!')), code('json', '{ "a": 1 }')));
    expect(editor.commands.undo()).toBe(true);
    expect(stored(editor)).toEqual(doc(paragraph(text('hi!')), code('json', '{"a":1}')));
    expect(editor.commands.undo()).toBe(true);
    expect(stored(editor)).toEqual(doc(paragraph(text('hi')), code('json', '{"a":1}')));
    unmount();

    // 2. Shared Yjs UndoManager (within 500ms captureTimeout).
    const shared = new Y.Doc();
    const para = new Y.XmlElement('paragraph');
    para.insert(0, [new Y.XmlText('hi')]);
    const block = new Y.XmlElement('codeBlock');
    block.setAttribute('language', 'json');
    block.insert(0, [new Y.XmlText('{"a":1}')]);
    shared.getXmlFragment(BODY_FIELD).insert(0, [para, block]);

    const yRender = render(BodyEditor, { doc: null, collab: shared });
    const yEditor = editorIn(yRender.container);
    const yBtn = yRender.container.querySelector<HTMLButtonElement>('button.doc-code-tidy');
    if (!yBtn) throw new Error('missing Yjs format button');

    yEditor.view.dispatch(yEditor.state.tr.insertText('!', 3));
    await fireEvent.click(yBtn);
    await vi.waitFor(() => {
      expect(yRender.container.querySelector('pre > code')?.textContent).toBe('{ "a": 1 }');
    });
    yEditor.view.dispatch(yEditor.state.tr.insertText('?', 4));
    expect(yRender.container.querySelector('p')?.textContent).toBe('hi!?');

    expect(yEditor.commands.undo()).toBe(true);
    expect(yRender.container.querySelector('p')?.textContent).toBe('hi!');
    expect(yRender.container.querySelector('pre > code')?.textContent).toBe('{ "a": 1 }');

    expect(yEditor.commands.undo()).toBe(true);
    expect(yRender.container.querySelector('p')?.textContent).toBe('hi!');
    expect(yRender.container.querySelector('pre > code')?.textContent).toBe('{"a":1}');

    expect(yEditor.commands.undo()).toBe(true);
    expect(yRender.container.querySelector('p')?.textContent).toBe('hi');
    yRender.unmount();
  });

  it('isolates immediate adjacent typing inside the formatted code block within 500ms into a separate ProseMirror undo group', async () => {
    const { container } = render(BodyEditor, {
      doc: doc(code('json', '{"a":1}')),
    });
    const editor = editorIn(container);
    const btn = container.querySelector<HTMLButtonElement>('button.doc-code-tidy');
    if (!btn) throw new Error('missing format button');

    // Type right before clicking Format (within newGroupDelay).
    editor.view.dispatch(editor.state.tr.insertText(' ', 2));
    expect(stored(editor)).toEqual(doc(code('json', '{ "a":1}')));

    await fireEvent.click(btn);
    await vi.waitFor(() => {
      expect(stored(editor)).toEqual(doc(code('json', '{ "a": 1 }')));
    });

    // Immediately type adjacent to the formatted text inside the SAME code block (< 500ms).
    const endOfCode = 1 + '{ "a": 1 }'.length;
    editor.view.dispatch(editor.state.tr.insertText('\n', endOfCode));
    expect(stored(editor)).toEqual(doc(code('json', '{ "a": 1 }\n')));

    // 1st undo reverts ONLY the post-format typing, keeping the formatted code intact.
    expect(editor.commands.undo()).toBe(true);
    expect(stored(editor)).toEqual(doc(code('json', '{ "a": 1 }')));

    // 2nd undo reverts ONLY the formatting step.
    expect(editor.commands.undo()).toBe(true);
    expect(stored(editor)).toEqual(doc(code('json', '{ "a":1}')));

    // 3rd undo reverts the pre-format typing.
    expect(editor.commands.undo()).toBe(true);
    expect(stored(editor)).toEqual(doc(code('json', '{"a":1}')));
  });
});

describe('BodyEditor whole-document tidy triggers', () => {
  it('runs on Ctrl+Alt+F, announces polite status, undoes in 1 step, and ignores read-only', async () => {
    const original = doc(
      paragraph(text('hello   ')),
      paragraph(),
      paragraph(),
      paragraph(),
      code('json', '{"a":1}'),
    );
    const { container, rerender } = render(BodyEditor, { doc: original });
    const editor = editorIn(container);
    const prose = container.querySelector<HTMLElement>('.ProseMirror');
    if (!prose) throw new Error('missing .ProseMirror');

    await fireEvent.keyDown(prose, { key: 'f', code: 'KeyF', ctrlKey: true, altKey: true });
    await vi.waitFor(() => {
      expect(stored(editor)).toEqual(
        doc(paragraph(text('hello')), paragraph(), code('json', '{ "a": 1 }')),
      );
    });
    const status = container.querySelector('.doc-editor-status');
    expect(status?.getAttribute('role')).toBe('status');
    expect(status?.textContent).toBe('Document tidied');

    expect(editor.commands.undo()).toBe(true);
    expect(stored(editor)).toEqual(original);
    // Subsequent user edit clears the tidy status announcement.
    await tick();
    expect(status?.textContent).toBe('');

    // Read-only mode refuses Mod-Alt-F.
    await rerender({ editable: false });
    await fireEvent.keyDown(prose, { key: 'f', code: 'KeyF', ctrlKey: true, altKey: true });
    await tick();
    expect(stored(editor)).toEqual(original);
  });

  it('allows subsequent upload failure notices to replace a tidy status', async () => {
    let resolveUpload!: (id: string) => void;
    const uploadFile = vi.fn(
      (_file: File) =>
        new Promise<string>((resolve) => {
          resolveUpload = resolve;
        }),
    );
    const { container } = render(BodyEditor, {
      doc: doc(
        paragraph(text('hello   ')),
        paragraph(),
        paragraph(),
        paragraph(),
        paragraph(text('after')),
      ),
      uploadFile,
    });
    const editor = editorIn(container);
    const prose = container.querySelector<HTMLElement>('.ProseMirror');
    if (!prose) throw new Error('missing .ProseMirror');

    // Place caret in the 2nd empty paragraph (which tidy will collapse/delete) and start a file upload.
    // Positions: p("hello   ") = 0..10 (size 10), empty p1 = 10..12, empty p2 = 12..14 (inside: 13).
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 13)));
    const file = new File(['%PDF'], 'notes.pdf', { type: 'application/pdf' });
    // Trigger upload via BodyUpload's file chooser hook so jsdom does not need posAtCoords.
    const clickSpy = vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(function (
      this: HTMLInputElement,
    ) {
      Object.defineProperty(this, 'files', { value: [file], configurable: true });
      this.dispatchEvent(new Event('change'));
    });
    expect(editor.storage.bodyUpload.choose()).toBe(true);
    clickSpy.mockRestore();
    await vi.waitFor(() => {
      expect(resolveUpload).toBeDefined();
    });

    // Run whole-document tidy while the upload is in flight: collapses the 3 empty paragraphs
    // (removing the upload placeholder's paragraph) and sets `said = { text: 'Document tidied', kind: 'tidy' }`.
    await fireEvent.keyDown(prose, { key: 'f', code: 'KeyF', ctrlKey: true, altKey: true });
    const status = container.querySelector('.doc-editor-status');
    await vi.waitFor(() => {
      expect(status?.textContent).toBe('Document tidied');
    });

    // Upload now completes with outcome `'gone'` -> must replace the tidy status, not be suppressed.
    resolveUpload('7x.pdf');
    await vi.waitFor(() => {
      expect(status?.textContent).toBe(m.editor_file_gone());
    });
  });
});
