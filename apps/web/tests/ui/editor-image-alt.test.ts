/**
 * Editing the `alt` description of a body image (`lib/editor/image-alt.ts`,
 * `ImageAltField.svelte`, `SelectionBubbleBar.svelte`): keyboard-accessible
 * inline editing on a selected image, read-mode `<img alt>` output, clearing
 * back to no `alt`, Escape cancellation without bubbling to enclosing dialogs,
 * and synchronization across collaborative Yjs rooms.
 */
import type { Editor } from '@tiptap/core';
import { NodeSelection } from '@tiptap/pm/state';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import BodyEditor from '$lib/editor/BodyEditor.svelte';
import BodyView from '$lib/editor/BodyView.svelte';
import { setFileSource, type FileSource } from '$lib/editor/files.ts';
import { MAX_IMAGE_ALT, setImageAltAt } from '$lib/editor/image-alt.ts';
import { toStoredDoc, type DocNode } from '$lib/editor/schema.ts';
import type { BodyDoc, BodyDocHears } from '$lib/state/backend.ts';

import { setup } from '../state/support.ts';
import { doc, image, paragraph, text } from '../support/body-docs.ts';

vi.mock('$lib/editor/diagram.ts', () => ({
  drawDiagram: () => Promise.resolve({ ok: false, reason: 'failed' }),
}));

Range.prototype.getClientRects = function getClientRects() {
  return [] as unknown as DOMRectList;
};
Range.prototype.getBoundingClientRect = function getBoundingClientRect() {
  return new DOMRect();
};

let previousSource: FileSource | undefined;
const openedRooms: BodyDoc[] = [];

beforeEach(() => {
  previousSource = setFileSource({ url: (fileId) => `/files/board-1/${fileId}` });
});

afterEach(() => {
  for (const room of openedRooms.splice(0)) room.close();
  if (previousSource) setFileSource(previousSource);
  cleanup();
  vi.restoreAllMocks();
});

function editorIn(container: HTMLElement): Editor {
  const root = container.querySelector<HTMLElement & { editor?: Editor }>('.ProseMirror');
  if (!root?.editor) throw new Error('no editor in the component');
  return root.editor;
}

const stored = (editor: Editor): DocNode => toStoredDoc(editor.getJSON() as DocNode);
const tool = (format: string): HTMLButtonElement | null =>
  document.querySelector<HTMLButtonElement>(`[data-format="${format}"]`);
const altInput = (): HTMLInputElement | null =>
  document.querySelector<HTMLInputElement>('[data-testid="image-alt-input"]');

async function selectFirstImage(content: DocNode, editable = true): Promise<Editor> {
  const { container } = render(BodyEditor, { doc: content, editable });
  const editor = editorIn(container);
  editor.view.dom.focus();
  editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, 0)));
  await tick();
  return editor;
}

describe('editing an image alt description in the body editor', () => {
  it('offers Alt text beside View larger in editable mode, moves with arrows, and hides in read-only mode', async () => {
    await selectFirstImage(doc(image('pic')));
    const altBtn = tool('alt');
    const zoomBtn = tool('zoom');
    expect(altBtn).not.toBeNull();
    expect(zoomBtn).not.toBeNull();
    expect(altBtn?.getAttribute('aria-pressed')).toBe('false');
    if (!altBtn || !zoomBtn) return;

    altBtn.focus();
    await fireEvent.keyDown(altBtn, { key: 'ArrowRight' });
    expect(document.activeElement).toBe(zoomBtn);
    await fireEvent.keyDown(zoomBtn, { key: 'ArrowLeft' });
    expect(document.activeElement).toBe(altBtn);

    cleanup();
    await selectFirstImage(doc(image('pic', 'Diagram')), false);
    expect(tool('alt')).toBeNull();
  });

  it('saves a new alt description with Enter, renders it on read-mode <img>, and clears it when emptied', async () => {
    const editor = await selectFirstImage(doc(image('pic')));
    const altBtn = tool('alt');
    if (!altBtn) throw new Error('missing alt button');
    await fireEvent.click(altBtn);

    const input = altInput();
    expect(input).not.toBeNull();
    expect(document.activeElement).toBe(input);
    if (!input) return;

    await fireEvent.input(input, { target: { value: '  Quarterly revenue chart  ' } });
    await fireEvent.keyDown(input, { key: 'Enter' });
    await tick();

    expect(altInput()).toBeNull();
    expect(stored(editor)).toEqual(doc(image('pic', 'Quarterly revenue chart')));
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
    expect(document.activeElement).toBe(editor.view.dom);
    expect(tool('alt')?.getAttribute('aria-pressed')).toBe('true');

    // Read-mode rendering outputs the exact alt text on <img>.
    const view = render(BodyView, { doc: stored(editor), zoomImages: false });
    const renderedImg = view.container.querySelector('img');
    expect(renderedImg?.getAttribute('alt')).toBe('Quarterly revenue chart');
    view.unmount();

    // Clearing the field removes the alt attribute cleanly.
    const reopenBtn = tool('alt');
    if (!reopenBtn) throw new Error('missing alt button');
    await fireEvent.click(reopenBtn);
    const reopened = altInput();
    expect(reopened?.value).toBe('Quarterly revenue chart');
    if (!reopened) return;
    await fireEvent.input(reopened, { target: { value: '   ' } });
    const saveBtn = document.querySelector<HTMLButtonElement>(
      '.doc-bubble button[aria-label="Save alt text"]',
    );
    if (!saveBtn) throw new Error('missing save button');
    await fireEvent.click(saveBtn);
    await tick();

    expect(stored(editor)).toEqual(doc(image('pic')));
    expect(tool('alt')?.getAttribute('aria-pressed')).toBe('false');
  });

  it('cancels on Escape without altering alt or propagating Escape to parent dialogs', async () => {
    const editor = await selectFirstImage(doc(image('pic', 'Original alt')));
    const altBtn = tool('alt');
    if (!altBtn) throw new Error('missing alt button');
    await fireEvent.click(altBtn);

    const input = altInput();
    if (!input) throw new Error('missing alt input');
    await fireEvent.input(input, { target: { value: 'Discarded draft' } });

    const bubbleEscape = vi.fn();
    document.addEventListener('keydown', bubbleEscape);
    await fireEvent.keyDown(input, { key: 'Escape' });
    document.removeEventListener('keydown', bubbleEscape);
    await tick();

    expect(bubbleEscape).not.toHaveBeenCalled();
    expect(altInput()).toBeNull();
    expect(stored(editor)).toEqual(doc(image('pic', 'Original alt')));
    expect(document.activeElement).toBe(editor.view.dom);

    // Pressing Escape while focused on the Save button also cancels cleanly without bubbling.
    const reopenAlt = tool('alt');
    if (!reopenAlt) throw new Error('missing alt button');
    await fireEvent.click(reopenAlt);
    const saveButton = document.querySelector<HTMLButtonElement>('[data-format="alt-save"]');
    if (!saveButton) throw new Error('missing alt-save button');
    saveButton.focus();
    const saveButtonEscape = vi.fn();
    document.addEventListener('keydown', saveButtonEscape);
    await fireEvent.keyDown(saveButton, { key: 'Escape' });
    document.removeEventListener('keydown', saveButtonEscape);
    await tick();

    expect(saveButtonEscape).not.toHaveBeenCalled();
    expect(altInput()).toBeNull();
    expect(document.activeElement).toBe(editor.view.dom);
  });

  it('offers image alt editing in the compact 390px touch phone bubble as well', async () => {
    vi.spyOn(window, 'matchMedia').mockImplementation((query: string): MediaQueryList => {
      const list = new EventTarget() as MediaQueryList;
      Object.assign(list, { matches: true, media: query, onchange: null });
      return list;
    });
    const editor = await selectFirstImage(doc(image('pic')));
    const altBtn = tool('alt');
    expect(altBtn).not.toBeNull();
    if (!altBtn) return;
    await fireEvent.click(altBtn);
    const input = altInput();
    expect(input?.getAttribute('enterkeyhint')).toBe('done');
    if (!input) return;
    await fireEvent.input(input, { target: { value: 'Mobile photo description' } });
    await fireEvent.keyDown(input, { key: 'Enter' });
    await tick();
    expect(stored(editor)).toEqual(doc(image('pic', 'Mobile photo description')));
  });

  it('propagates edited image alt text across collaborative Yjs editors', async () => {
    const { world, backend, other } = setup();
    const card = [...world.blocks.values()].find((block) => block.type === 'card' && block.body);
    if (!card) throw new Error('seed has no card with a body');
    const fileId = 'shared-chart-id';
    world.files.set(fileId, {
      fileId,
      containerId: card.containerId,
      name: 'chart.png',
      size: 12,
      contentType: 'image/png',
    });
    card.body = doc(image(fileId));

    const hears = (): BodyDocHears => ({ state: () => undefined, discarded: () => undefined });
    const rooms = [backend, other].map((reader) =>
      reader.openDoc('w', card.containerId, card.id, hears()),
    );
    openedRooms.push(...rooms);
    await vi.waitFor(() => {
      for (const room of rooms) expect(room.state.status).toBe('joined');
    });

    const [mine, theirs] = rooms.map((room) => {
      const { container } = render(BodyEditor, { doc: null, collab: room.state.doc });
      return editorIn(container);
    });
    if (!mine || !theirs) throw new Error('missing collaborative editors');

    mine.view.dom.focus();
    mine.view.dispatch(mine.state.tr.setSelection(NodeSelection.create(mine.state.doc, 0)));
    await tick();

    const altBtn = tool('alt');
    if (!altBtn) throw new Error('missing alt button');
    await fireEvent.click(altBtn);
    const input = altInput();
    if (!input) throw new Error('missing alt input');
    await fireEvent.input(input, { target: { value: 'Architecture overview diagram' } });
    await fireEvent.keyDown(input, { key: 'Enter' });

    await vi.waitFor(() => {
      expect(stored(theirs)).toEqual(doc(image(fileId, 'Architecture overview diagram')));
    });
  });

  it('closes without overwriting a neighbouring image when a collaborator deletes the edited image', async () => {
    const { world, backend, other } = setup();
    const card = [...world.blocks.values()].find((block) => block.type === 'card' && block.body);
    if (!card) throw new Error('seed has no card with a body');
    for (const fileId of ['img-a', 'img-b']) {
      world.files.set(fileId, {
        fileId,
        containerId: card.containerId,
        name: `${fileId}.png`,
        size: 12,
        contentType: 'image/png',
      });
    }
    card.body = doc(image('img-a', 'First'), image('img-b', 'Second'));

    const hears = (): BodyDocHears => ({ state: () => undefined, discarded: () => undefined });
    const rooms = [backend, other].map((reader) =>
      reader.openDoc('w', card.containerId, card.id, hears()),
    );
    openedRooms.push(...rooms);
    await vi.waitFor(() => {
      for (const room of rooms) expect(room.state.status).toBe('joined');
    });

    const [mine, theirs] = rooms.map((room) => {
      const { container } = render(BodyEditor, { doc: null, collab: room.state.doc });
      return editorIn(container);
    });
    if (!mine || !theirs) throw new Error('missing collaborative editors');

    // Select the first image (`img-a`) and begin typing a new alt draft.
    mine.view.dom.focus();
    mine.view.dispatch(mine.state.tr.setSelection(NodeSelection.create(mine.state.doc, 0)));
    await tick();
    const altBtn = tool('alt');
    if (!altBtn) throw new Error('missing alt button');
    await fireEvent.click(altBtn);
    const input = altInput();
    if (!input) throw new Error('missing alt input');
    await fireEvent.input(input, { target: { value: 'Draft intended for img-a' } });

    // Collaborator deletes `img-a` (first node, size 1).
    theirs.view.dispatch(theirs.state.tr.delete(0, 1));

    await vi.waitFor(() => {
      expect(altInput()).toBeNull();
      expect(stored(mine)).toEqual(doc(image('img-b', 'Second')));
    });

    // Even when two adjacent images share the exact same `fileId`, deleting the first never overwrites the second.
    theirs.commands.setContent(doc(image('img-a', 'Twin 1'), image('img-a', 'Twin 2')));
    await vi.waitFor(() => {
      expect(stored(mine)).toEqual(doc(image('img-a', 'Twin 1'), image('img-a', 'Twin 2')));
    });
    mine.view.dom.focus();
    mine.view.dispatch(mine.state.tr.setSelection(NodeSelection.create(mine.state.doc, 0)));
    await tick();
    const twinAltBtn = tool('alt');
    if (!twinAltBtn) throw new Error('missing twin alt button');
    await fireEvent.click(twinAltBtn);
    const twinInput = altInput();
    if (!twinInput) throw new Error('missing twin alt input');
    await fireEvent.input(twinInput, { target: { value: 'Draft for Twin 1 only' } });

    theirs.view.dispatch(theirs.state.tr.delete(0, 1));
    await vi.waitFor(() => {
      expect(altInput()).toBeNull();
      expect(stored(mine)).toEqual(doc(image('img-a', 'Twin 2')));
    });
  });

  it('truncates astral characters without leaving lone surrogates and resets describing when selection leaves the image', async () => {
    const editor = await selectFirstImage(doc(image('pic'), paragraph(text('Paragraph'))));
    // `'🎨'` is a surrogate pair across indices 999..1000 when preceded by 999 BMP chars.
    setImageAltAt(editor, 0, 'pic', `${'a'.repeat(MAX_IMAGE_ALT - 1)}🎨`);
    const saved = editor.state.doc.nodeAt(0)?.attrs.alt as string;
    expect(saved).toBe('a'.repeat(MAX_IMAGE_ALT - 1));

    const altBtn = tool('alt');
    if (!altBtn) throw new Error('missing alt button');
    await fireEvent.click(altBtn);
    expect(altInput()).not.toBeNull();

    // Moving selection away from the image closes the alt field so re-selecting shows toolbar buttons.
    editor.commands.setTextSelection(2);
    await tick();
    expect(altInput()).toBeNull();
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, 0)));
    await tick();
    expect(altInput()).toBeNull();
    expect(tool('alt')).not.toBeNull();
  });
});
