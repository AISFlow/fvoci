/**
 * Where the reader's caret goes when the body's editor is made: where they
 * tapped the body while it was still shown read-only (the room's document
 * had not arrived), or, when the editor is made again for another document
 * of the room while the reader was in it, where the caret was in the one
 * before. Both are held as a point within the body (from its top left
 * corner, so that scrolling the card meanwhile does not move it) and found
 * in the new editor once it is there: no position of one document is used
 * in another, or after the wait. When no line of text is found there, the
 * new editor neither takes a caret nor the focus.
 *
 * Only a press on the read-only view that did not move (a tap, a click, not
 * a scroll) counts. The caret is followed only while the editor has the
 * focus, once a frame at most. Nothing here imports the editor's code: this
 * is part of the first screen, and the editor is not (editor-chunk.svelte.ts).
 */
import type { Editor } from '@tiptap/core';

/** How long a tap on the read-only body still counts once the editor is there. */
const PRESS_KEPT = 5000;
/** How far a press may move, in pixels, and still be a tap. */
const SLOP = 8;

/** A point within the body, from its top left corner. */
interface Point {
  dx: number;
  dy: number;
}

export interface CaretKeeper {
  /** Watches the taps on the read-only view of the body: an attachment. */
  watch: (view: HTMLElement) => () => void;
  /** An editor was made: the caret is put where it belongs, if anywhere, once it may write. */
  take: (editor: Editor, writable: boolean) => () => void;
  /** The editor may write now, or may not: puts the caret where it waited, once. */
  ready: (editor: Editor, writable: boolean) => void;
  /** The editor is about to leave the page: reads where its caret was while still drawn. */
  leave: (editor: Editor) => void;
}

interface BoundEditor {
  flush: () => void;
  placed: (fallback: Point) => void;
}

interface PendingPlacement {
  editor: Editor;
  before: Point | undefined;
  pressed: (Point & { at: number }) | undefined;
  place: () => void;
  unwatch: () => void;
}

/** Whether another field or control outside the editor (not a container holding it) has the focus. */
function focusedElsewhere(editor: Editor): boolean {
  const dom = editor.view.dom;
  if (!dom.isConnected) return false;
  const focused = dom.ownerDocument.activeElement;
  return focused !== null && !dom.contains(focused) && !focused.contains(dom);
}

/** Where the caret of an editor is drawn, within the editor; undefined when it is not drawn. */
function caretOf(editor: Editor): Point | undefined {
  if (editor.isDestroyed || !editor.view.dom.isConnected) return undefined;
  try {
    const box = editor.view.dom.getBoundingClientRect();
    const drawn = editor.view.coordsAtPos(editor.state.selection.head);
    return { dx: drawn.left - box.left, dy: (drawn.top + drawn.bottom) / 2 - box.top };
  } catch {
    return undefined;
  }
}

/** Puts the caret at a point of the body in a new editor, with the focus, if a line is there. */
function placeAt(editor: Editor, point: Point): boolean {
  try {
    const box = editor.view.dom.getBoundingClientRect();
    const found = editor.view.posAtCoords({ left: box.left + point.dx, top: box.top + point.dy });
    if (!found || !editor.state.doc.resolve(found.pos).parent.inlineContent) return false;
    editor.commands.setTextSelection(found.pos);
    // ProseMirror's own focus, which does not scroll the page.
    editor.view.focus();
    return true;
  } catch {
    // Not found in this drawing (inside a widget): the new editor's own caret stands.
    return false;
  }
}

/** Watches taps on the read-only view of the body and reports each tap's point and time. */
function watchTaps(view: HTMLElement, onTap: (tap: Point & { at: number }) => void): () => void {
  let down: { x: number; y: number } | undefined;
  const pressed = (event: PointerEvent): void => {
    // A press that opens an image larger is the image's, not a place for the caret.
    const target = event.target;
    if (target instanceof Element && target.closest('[data-zoomable]')) return;
    down = { x: event.clientX, y: event.clientY };
  };
  const released = (event: PointerEvent): void => {
    if (!down) return;
    const moved = Math.hypot(event.clientX - down.x, event.clientY - down.y);
    if (moved <= SLOP) {
      const box = view.getBoundingClientRect();
      onTap({ dx: event.clientX - box.left, dy: event.clientY - box.top, at: Date.now() });
    }
    down = undefined;
  };
  const cancelled = (): void => {
    down = undefined;
  };
  view.addEventListener('pointerdown', pressed);
  view.addEventListener('pointerup', released);
  view.addEventListener('pointercancel', cancelled);
  return () => {
    view.removeEventListener('pointerdown', pressed);
    view.removeEventListener('pointerup', released);
    view.removeEventListener('pointercancel', cancelled);
  };
}

/** Follows an editor's caret while the reader is in it and flushes before read-only blur or removal. */
function bindEditor(
  editor: Editor,
  onHold: (point: Point) => void,
  onClear: () => void,
): BoundEditor {
  let frame: number | undefined;
  let destroyed = false;
  let inEditor = false;

  const cancelFrame = (): void => {
    if (frame !== undefined) {
      cancelAnimationFrame(frame);
      frame = undefined;
    }
  };
  const flush = (): void => {
    cancelFrame();
    if (inEditor && !destroyed && !editor.isDestroyed && editor.view.dom.isConnected) {
      const point = caretOf(editor);
      if (point) onHold(point);
    }
  };
  const follow = (): void => {
    if (destroyed || editor.isDestroyed || !editor.isFocused) return;
    inEditor = true;
    if (frame !== undefined) return;
    frame = requestAnimationFrame(() => {
      frame = undefined;
      if (!destroyed && !editor.isDestroyed && editor.isFocused) {
        inEditor = true;
        const point = caretOf(editor);
        if (point) onHold(point);
      }
    });
  };

  editor.on('focus', () => {
    if (destroyed || editor.isDestroyed) return;
    inEditor = true;
    follow();
  });
  editor.on('selectionUpdate', follow);
  // Turned read-only (the document is sent again) or unmounted while replacing the document
  // is no leaving: the caret is kept for the next editor. Leaving a live editor lets it go.
  editor.on('blur', () => {
    if (destroyed || editor.isDestroyed) return;
    if (editor.isEditable && editor.view.dom.isConnected) {
      cancelFrame();
      inEditor = false;
      onClear();
    } else if (inEditor) {
      flush();
    }
  });
  editor.on('destroy', () => {
    flush();
    destroyed = true;
  });

  return {
    flush,
    placed: (fallback) => {
      if (destroyed || editor.isDestroyed) return;
      inEditor = true;
      onHold(caretOf(editor) ?? fallback);
    },
  };
}

/** Builds a deferred caret placement that cancels itself if focus moves outside `editor`. */
function makePending(
  editor: Editor,
  writable: boolean,
  before: Point | undefined,
  pressed: (Point & { at: number }) | undefined,
  bound: BoundEditor,
  onCancel: () => void,
): PendingPlacement {
  const dom = editor.view.dom;
  const owner = dom.ownerDocument;
  const onFocusIn = (event: FocusEvent): void => {
    const target = event.target;
    if (target instanceof Node && !dom.contains(target)) onCancel();
  };
  const onFocusOut = (event: FocusEvent): void => {
    if (!dom.isConnected) return;
    const next = event.relatedTarget;
    if (next === null || !(next instanceof Node) || !dom.contains(next)) onCancel();
  };
  const unwatch = (): void => {
    owner.removeEventListener('focusin', onFocusIn, true);
    owner.removeEventListener('focusout', onFocusOut, true);
  };
  if (!writable) {
    owner.addEventListener('focusin', onFocusIn, true);
    owner.addEventListener('focusout', onFocusOut, true);
  }
  editor.on('destroy', unwatch);
  return {
    editor,
    before,
    pressed,
    unwatch,
    place: () => {
      const target =
        before ?? (pressed && Date.now() - pressed.at <= PRESS_KEPT ? pressed : undefined);
      if (target && placeAt(editor, target)) bound.placed({ dx: target.dx, dy: target.dy });
    },
  };
}

export function keepCaret(): CaretKeeper {
  let press: (Point & { at: number }) | undefined;
  /** The caret of the editor the reader is in; undefined once they left it. */
  let held: Point | undefined;
  let active: Editor | undefined;
  let pending: PendingPlacement | undefined;
  const leaves = new WeakMap<Editor, () => void>();

  const clearPending = (): void => {
    if (!pending) return;
    const current = pending;
    pending = undefined;
    current.unwatch();
  };

  const ready = (editor: Editor, writable: boolean): void => {
    if (!writable || editor.isDestroyed || pending?.editor !== editor) return;
    const waiting = pending;
    clearPending();
    if (!focusedElsewhere(editor)) waiting.place();
  };

  return {
    watch: (view) =>
      watchTaps(view, (tap) => {
        clearPending();
        press = tap;
        held = undefined;
      }),

    take(editor, writable) {
      const before = held ?? pending?.before;
      const pressed = press ?? pending?.pressed;
      clearPending();
      held = undefined;
      press = undefined;
      active = editor;
      const bound = bindEditor(
        editor,
        (point) => {
          held = point;
        },
        () => {
          if (active === editor) held = undefined;
        },
      );
      leaves.set(editor, bound.flush);
      if ((before || pressed) && !focusedElsewhere(editor)) {
        pending = makePending(editor, writable, before, pressed, bound, clearPending);
      }
      ready(editor, writable);
      return bound.flush;
    },

    ready,

    leave(editor) {
      leaves.get(editor)?.();
    },
  };
}
