/**
 * Caret preservation across editor replacement (`features/card/caret-keeper.ts`):
 * verifies deferred `ready` placement when an editor mounts read-only during
 * `'receiving'`, synchronous WebKit `blur` flushing on `setEditable(false)`
 * before `requestAnimationFrame`, and pre-destroy flushing before DOM detach.
 */
import type { Editor } from '@tiptap/core';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { keepCaret } from '$lib/features/card/caret-keeper.ts';

interface FakeEditorControl {
  readonly editor: Editor;
  readonly dom: HTMLDivElement;
  readonly selectedPos: () => number | undefined;
  readonly focusCalls: () => number;
  setSelectionHead: (head: number) => void;
  setFocused: (focused: boolean) => void;
  setEditable: (editable: boolean) => void;
  emit: (event: 'focus' | 'selectionUpdate' | 'blur' | 'destroy') => void;
}

function fakeEditor(caretPoint = { left: 142, top: 210, bottom: 230 }): FakeEditorControl {
  const dom = document.createElement('div');
  document.body.appendChild(dom);
  dom.getBoundingClientRect = () =>
    dom.isConnected ? new DOMRect(100, 200, 400, 120) : new DOMRect(0, 0, 0, 0);

  const listeners = new Map<string, (() => void)[]>();
  let focused = false;
  let editable = true;
  let destroyed = false;
  let head = 6;
  let selected: number | undefined;
  let focusedCount = 0;

  const selection = {
    get head() {
      return head;
    },
  };

  const editor = {
    get isFocused() {
      return focused;
    },
    get isEditable() {
      return editable;
    },
    get isDestroyed() {
      return destroyed;
    },
    state: {
      selection,
      doc: {
        resolve: () => ({ parent: { inlineContent: true } }),
      },
    },
    view: {
      dom,
      coordsAtPos: (pos: number) =>
        !dom.isConnected
          ? { left: 0, top: 0, bottom: 0 }
          : pos === 6
            ? caretPoint
            : { left: 100, top: 210, bottom: 230 },
      posAtCoords: ({ left, top }: { left: number; top: number }) =>
        Math.round(left) === caretPoint.left &&
        Math.round(top) === (caretPoint.top + caretPoint.bottom) / 2
          ? { pos: 6, inside: 0 }
          : null,
      focus: () => {
        focused = true;
        focusedCount += 1;
      },
    },
    commands: {
      setTextSelection: (pos: number) => {
        head = pos;
        selected = pos;
        return true;
      },
    },
    on: (event: string, fn: () => void) => {
      const list = listeners.get(event) ?? [];
      list.push(fn);
      listeners.set(event, list);
      return editor;
    },
  } as unknown as Editor;

  return {
    editor,
    dom,
    selectedPos: () => selected,
    focusCalls: () => focusedCount,
    setSelectionHead: (next) => {
      head = next;
    },
    setFocused: (next) => {
      focused = next;
    },
    setEditable: (next) => {
      editable = next;
    },
    emit: (event) => {
      for (const fn of listeners.get(event) ?? []) fn();
      if (event === 'destroy') destroyed = true;
    },
  };
}

afterEach(() => {
  document.body.innerHTML = '';
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('keepCaret across editor replacement', () => {
  it('keeps the caret when blur fires on a detached editable DOM (WebKit {#key} unmount), and clears it on a connected blur', () => {
    let queuedFrame: FrameRequestCallback | undefined;
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      queuedFrame = cb;
      return 1;
    });
    vi.stubGlobal('cancelAnimationFrame', vi.fn());

    const keeper = keepCaret();
    const first = fakeEditor();
    keeper.take(first.editor, true);

    first.setFocused(true);
    first.emit('selectionUpdate');
    queuedFrame?.(16);

    // Svelte `{#key doc}` removes the DOM first, firing WebKit `blur` while `isEditable` is still true.
    first.dom.remove();
    first.setFocused(false);
    first.emit('blur');
    first.emit('destroy');

    const second = fakeEditor();
    keeper.take(second.editor, true);
    expect(second.selectedPos()).toBe(6);
    expect(second.focusCalls()).toBe(1);

    // A real blur on a still-connected editable editor clears `held`.
    second.emit('selectionUpdate');
    queuedFrame?.(32);
    second.setFocused(false);
    second.emit('blur');

    const third = fakeEditor();
    keeper.take(third.editor, true);
    expect(third.selectedPos()).toBeUndefined();
    expect(third.focusCalls()).toBe(0);
  });

  it('flushes a pending animation-frame caret sample on destroy before cancelling the frame', () => {
    const cancelSpy = vi.fn();
    vi.stubGlobal('requestAnimationFrame', () => 7);
    vi.stubGlobal('cancelAnimationFrame', cancelSpy);

    const keeper = keepCaret();
    const first = fakeEditor();
    keeper.take(first.editor, true);

    first.setFocused(true);
    first.emit('selectionUpdate');
    // Unmounted before `requestAnimationFrame` ran; `destroy` flushes while connected and focused.
    first.emit('destroy');
    first.emit('blur');
    expect(cancelSpy).toHaveBeenCalledWith(7);

    const second = fakeEditor();
    keeper.take(second.editor, true);
    expect(second.selectedPos()).toBe(6);
    expect(second.focusCalls()).toBe(1);
  });

  it('defers placement across take(newEditor, false) during receiving and places once on ready(newEditor, true)', () => {
    let queuedFrame: FrameRequestCallback | undefined;
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      queuedFrame = cb;
      return 1;
    });
    vi.stubGlobal('cancelAnimationFrame', vi.fn());

    const keeper = keepCaret();
    const first = fakeEditor();
    keeper.take(first.editor, true);

    first.setFocused(true);
    first.emit('focus');
    queuedFrame?.(16);
    keeper.leave(first.editor);
    first.dom.remove();
    first.setFocused(false);
    first.emit('blur');
    first.emit('destroy');

    // Replacement mounts while `room.status === 'receiving'` (`writable === false`).
    const second = fakeEditor();
    second.setEditable(false);
    keeper.take(second.editor, false);
    keeper.ready(second.editor, false);
    expect(second.selectedPos()).toBeUndefined();
    expect(second.focusCalls()).toBe(0);

    // `room.status` turns `'joined'` (`writable === true`): places at `before` and focuses once.
    second.setEditable(true);
    keeper.ready(second.editor, true);
    expect(second.selectedPos()).toBe(6);
    expect(second.focusCalls()).toBe(1);

    // Subsequent `ready(second, true)` calls do not re-place or re-focus.
    keeper.ready(second.editor, true);
    expect(second.focusCalls()).toBe(1);
  });

  it('respects PRESS_KEPT when a read-only tap waits through take(editor, false) until ready(editor, true)', () => {
    vi.useFakeTimers();
    vi.setSystemTime(10_000);

    const keeper = keepCaret();
    const view = document.createElement('div');
    document.body.appendChild(view);
    view.getBoundingClientRect = () => new DOMRect(100, 200, 400, 120);
    const detach = keeper.watch(view);

    view.dispatchEvent(
      new PointerEvent('pointerdown', { clientX: 142, clientY: 220, bubbles: true }),
    );
    view.dispatchEvent(
      new PointerEvent('pointerup', { clientX: 142, clientY: 220, bubbles: true }),
    );
    detach();

    const withinWindow = fakeEditor();
    keeper.take(withinWindow.editor, false);
    vi.advanceTimersByTime(4900);
    keeper.ready(withinWindow.editor, true);
    expect(withinWindow.selectedPos()).toBe(6);
    expect(withinWindow.focusCalls()).toBe(1);

    // Expired tap (> 5000ms) is ignored when `ready` eventually flips to true.
    const keeperExpired = keepCaret();
    const detachExpired = keeperExpired.watch(view);
    view.dispatchEvent(
      new PointerEvent('pointerdown', { clientX: 142, clientY: 220, bubbles: true }),
    );
    view.dispatchEvent(
      new PointerEvent('pointerup', { clientX: 142, clientY: 220, bubbles: true }),
    );
    detachExpired();

    const expired = fakeEditor();
    keeperExpired.take(expired.editor, false);
    vi.advanceTimersByTime(5001);
    keeperExpired.ready(expired.editor, true);
    expect(expired.selectedPos()).toBeUndefined();
    expect(expired.focusCalls()).toBe(0);
  });

  it('flushes caretOf(editor) into held when setEditable(false) fires blur before requestAnimationFrame runs', () => {
    let queuedFrame: FrameRequestCallback | undefined;
    const cancelSpy = vi.fn();
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      queuedFrame = cb;
      return 11;
    });
    vi.stubGlobal('cancelAnimationFrame', cancelSpy);

    const keeper = keepCaret();
    const first = fakeEditor();
    keeper.take(first.editor, true);

    // Reader focuses at start (pos 1) and types to pos 6 before the queued animation frame fires.
    first.setSelectionHead(1);
    first.setFocused(true);
    first.emit('focus');
    first.setSelectionHead(6);
    first.emit('selectionUpdate');

    // `room.status` turns `'receiving'` -> `editor.setEditable(false)` blurs on WebKit before rAF.
    first.setEditable(false);
    first.setFocused(false);
    first.emit('blur');
    expect(cancelSpy).toHaveBeenCalledWith(11);

    // Even if a stale frame callback were invoked later while unfocused, `held` was already flushed.
    queuedFrame?.(16);

    first.dom.remove();
    first.emit('destroy');

    const second = fakeEditor();
    keeper.take(second.editor, true);
    expect(second.selectedPos()).toBe(6);
    expect(second.focusCalls()).toBe(1);
  });

  it('captures a pending animation-frame caret sample via pre-destroy flush before view.dom detaches', () => {
    const cancelSpy = vi.fn();
    vi.stubGlobal('requestAnimationFrame', () => 19);
    vi.stubGlobal('cancelAnimationFrame', cancelSpy);

    const keeper = keepCaret();
    const first = fakeEditor();
    const flushFirst = keeper.take(first.editor, true);

    first.setFocused(true);
    first.emit('focus');
    first.emit('selectionUpdate');

    // Pre-destroy flush (`keeper.leave` / cleanup from `take`) runs while `view.dom` is still connected,
    // before Svelte removes the `{#key doc}` block DOM and before `editor.destroy()` runs.
    keeper.leave(first.editor);
    flushFirst();
    expect(cancelSpy).toHaveBeenCalledWith(19);

    // Now DOM detaches (zeroing rects) and Tiptap destroys the editor.
    first.dom.remove();
    first.setFocused(false);
    first.emit('blur');
    first.emit('destroy');

    const second = fakeEditor();
    keeper.take(second.editor, true);
    expect(second.selectedPos()).toBe(6);
    expect(second.focusCalls()).toBe(1);
  });

  it('cancels deferred placement instead of stealing focus when the user focuses another element before ready(editor, true)', () => {
    let queuedFrame: FrameRequestCallback | undefined;
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      queuedFrame = cb;
      return 23;
    });
    vi.stubGlobal('cancelAnimationFrame', vi.fn());

    // 1. Focus moved to an external field while `second` is waiting read-only (`focusin` + `activeElement` check),
    //    even if that external field blurs back to `document.body` before `ready(second, true)` runs.
    const keeper = keepCaret();
    const first = fakeEditor();
    keeper.take(first.editor, true);
    first.setFocused(true);
    first.emit('focus');
    queuedFrame?.(16);
    keeper.leave(first.editor);
    first.dom.remove();
    first.setFocused(false);
    first.emit('blur');
    first.emit('destroy');

    const titleInput = document.createElement('input');
    document.body.appendChild(titleInput);

    const second = fakeEditor();
    second.setEditable(false);
    keeper.take(second.editor, false);

    // User clicks into the card title while the body is still `'receiving'`.
    titleInput.focus();
    expect(document.activeElement).toBe(titleInput);

    second.setEditable(true);
    keeper.ready(second.editor, true);
    expect(second.selectedPos()).toBeUndefined();
    expect(second.focusCalls()).toBe(0);
    expect(document.activeElement).toBe(titleInput);

    // 2. Also cancelled when focus moved to `titleInput` and blurred back to `body` before `ready` ran.
    titleInput.blur();
    const keeperBlurredBack = keepCaret();
    const third = fakeEditor();
    keeperBlurredBack.take(third.editor, true);
    third.setFocused(true);
    third.emit('focus');
    queuedFrame?.(32);
    keeperBlurredBack.leave(third.editor);
    third.dom.remove();
    third.setFocused(false);
    third.emit('blur');
    third.emit('destroy');

    const fourth = fakeEditor();
    fourth.setEditable(false);
    keeperBlurredBack.take(fourth.editor, false);
    titleInput.focus();
    titleInput.blur();
    expect(document.activeElement).toBe(document.body);

    fourth.setEditable(true);
    keeperBlurredBack.ready(fourth.editor, true);
    expect(fourth.selectedPos()).toBeUndefined();
    expect(fourth.focusCalls()).toBe(0);
  });

  it('cancels pending placement when focus leaves to document.body after take() ran with external or editor focus', () => {
    let queuedFrame: FrameRequestCallback | undefined;
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      queuedFrame = cb;
      return 31;
    });
    vi.stubGlobal('cancelAnimationFrame', vi.fn());

    // 1. External control is already focused when `take(second, false)` runs, then blurs to `document.body`.
    const keeper = keepCaret();
    const first = fakeEditor();
    keeper.take(first.editor, true);
    first.setFocused(true);
    first.emit('focus');
    queuedFrame?.(16);
    keeper.leave(first.editor);
    first.dom.remove();
    first.setFocused(false);
    first.emit('blur');
    first.emit('destroy');

    const externalInput = document.createElement('input');
    document.body.appendChild(externalInput);
    externalInput.focus();
    expect(document.activeElement).toBe(externalInput);

    const second = fakeEditor();
    second.setEditable(false);
    keeper.take(second.editor, false);

    // External control blurs to `document.body` before `ready(second, true)` arrives.
    externalInput.blur();
    expect(document.activeElement).toBe(document.body);

    second.setEditable(true);
    keeper.ready(second.editor, true);
    expect(second.selectedPos()).toBeUndefined();
    expect(second.focusCalls()).toBe(0);
    expect(document.activeElement).toBe(document.body);

    // 2. Editor DOM itself receives focus while read-only, then blurs to `document.body` before `ready(fourth, true)`.
    const keeperFromEditor = keepCaret();
    const third = fakeEditor();
    keeperFromEditor.take(third.editor, true);
    third.setFocused(true);
    third.emit('focus');
    queuedFrame?.(32);
    keeperFromEditor.leave(third.editor);
    third.dom.remove();
    third.setFocused(false);
    third.emit('blur');
    third.emit('destroy');

    const fourth = fakeEditor();
    fourth.dom.tabIndex = 0;
    fourth.setEditable(false);
    keeperFromEditor.take(fourth.editor, false);
    fourth.dom.focus();
    expect(document.activeElement).toBe(fourth.dom);
    fourth.dom.blur();
    expect(document.activeElement).toBe(document.body);

    fourth.setEditable(true);
    keeperFromEditor.ready(fourth.editor, true);
    expect(fourth.selectedPos()).toBeUndefined();
    expect(fourth.focusCalls()).toBe(0);
    expect(document.activeElement).toBe(document.body);
  });

  it('pins ancestor focusin cancellation and take() external-focus guard when no focusout follows', () => {
    let queuedFrame: FrameRequestCallback | undefined;
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      queuedFrame = cb;
      return 41;
    });
    vi.stubGlobal('cancelAnimationFrame', vi.fn());

    // 1. Focusing an ancestor container of `editor.view.dom` (which `focusedElsewhere` exempts)
    //    must still cancel pending placement via `onFocusIn` (`!dom.contains(target)`).
    const keeperAncestor = keepCaret();
    const first = fakeEditor();
    keeperAncestor.take(first.editor, true);
    first.setFocused(true);
    first.emit('focus');
    queuedFrame?.(16);
    keeperAncestor.leave(first.editor);
    first.dom.remove();
    first.setFocused(false);
    first.emit('blur');
    first.emit('destroy');

    const dialogWrapper = document.createElement('div');
    dialogWrapper.tabIndex = -1;
    document.body.appendChild(dialogWrapper);

    const second = fakeEditor();
    dialogWrapper.appendChild(second.dom);
    second.setEditable(false);
    keeperAncestor.take(second.editor, false);

    // Focus moves from `document.body` to `dialogWrapper` (an ancestor of `second.dom`).
    dialogWrapper.focus();
    expect(document.activeElement).toBe(dialogWrapper);

    second.setEditable(true);
    keeperAncestor.ready(second.editor, true);
    expect(second.selectedPos()).toBeUndefined();
    expect(second.focusCalls()).toBe(0);
    expect(document.activeElement).toBe(dialogWrapper);

    // 2. When another element ALREADY holds focus at `take(fourth, false)` time and is then
    //    removed from the DOM (resetting `activeElement` to `body` without `focusin`/`focusout`),
    //    `take()`'s `!focusedElsewhere(editor)` guard must have refused to create `pending`.
    const keeperPreFocused = keepCaret();
    const third = fakeEditor();
    keeperPreFocused.take(third.editor, true);
    third.setFocused(true);
    third.emit('focus');
    queuedFrame?.(32);
    keeperPreFocused.leave(third.editor);
    third.dom.remove();
    third.setFocused(false);
    third.emit('blur');
    third.emit('destroy');

    const transientInput = document.createElement('input');
    document.body.appendChild(transientInput);
    transientInput.focus();
    expect(document.activeElement).toBe(transientInput);

    const fourth = fakeEditor();
    fourth.setEditable(false);
    keeperPreFocused.take(fourth.editor, false);

    // Removing the focused node drops `activeElement` to `body` without dispatching `focusout`.
    transientInput.remove();
    expect(document.activeElement).toBe(document.body);

    fourth.setEditable(true);
    keeperPreFocused.ready(fourth.editor, true);
    expect(fourth.selectedPos()).toBeUndefined();
    expect(fourth.focusCalls()).toBe(0);
  });
});
