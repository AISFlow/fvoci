/**
 * Which body asked for the filing comparison studio, that body's editor
 * now, and whether the studio is open: made by the page that draws bodies,
 * handed to its editors as `show` and to its FilingCompareHost, which loads
 * the studio on the first opening. A body is known by its card's or page's
 * id, which the page tells (`adopt`) each time it makes the body's editor:
 * so the studio follows its body to the editor made anew when the body's
 * room is joined again, and keeps what was compared for it (studio.svelte.ts).
 *
 * Only types come from the studio's state here: the page that holds this
 * fetches none of the studio's code.
 */
import type { Editor } from '@tiptap/core';

import type { FilingStudio, FilingStudioHolder } from './studio.svelte.ts';

export class FilingCompareOpener implements FilingStudioHolder {
  open = $state(false);
  /** The body the studio is for: a card's or a page's id. */
  body = $state<string | undefined>();
  /** That body's editor now, made anew when its room is joined again. */
  editor = $state.raw<Editor | undefined>();
  /** The studio's state for the last body it was opened for (`filingStudioFor`): not reactive. */
  kept: { body: string; studio: FilingStudio } | undefined;

  /** The body each editor was made for. */
  readonly #bodies = new WeakMap<Editor, string>();
  #unnamed = 0;

  /** Tells the opener that `editor` is the editor of `body` now: made, or made anew. */
  readonly adopt = (body: string, editor: Editor): void => {
    this.#bodies.set(editor, body);
    if (this.body === body) this.editor = editor;
  };

  /** Opens the studio for `target`, the editor whose body it puts into. */
  readonly show = (target: Editor): void => {
    let body = this.#bodies.get(target);
    if (body === undefined) {
      // An editor no page named is a body of its own.
      this.#unnamed += 1;
      body = `editor-${this.#unnamed}`;
      this.#bodies.set(target, body);
    }
    this.body = body;
    this.editor = target;
    this.open = true;
  };
}
