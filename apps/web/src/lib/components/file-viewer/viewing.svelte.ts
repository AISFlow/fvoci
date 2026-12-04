/**
 * The file open in the viewer: opened from a card's attachments, or from a
 * body's file block, in the editor or where a body is only shown, on any
 * screen of the app or of a public link. One at a time:
 * `FileViewerHost.svelte`, which the app's frame mounts once, shows it.
 *
 * When the viewer closes, the focus goes where the opener says (`back`):
 * the name or the link the file was opened from, or what was drawn in its
 * place meanwhile; from the editor's selected block, the editor, whose
 * selection is still the block, so that Delete deletes it and the arrows
 * move on from it. It goes there once the viewer is gone (`returnFocus`):
 * until then the viewer's dialog holds the focus in itself.
 *
 * A Hangul document's version can be handed on to the editor (`edit`), which
 * then takes the viewer's place; when the editor is closed the viewer is
 * shown again, made anew, so that it reads the file as it is by then. The
 * editor comes with the file's lease (lease.svelte.ts), which goes when it is
 * closed; the viewer asks who edits the file once the lease went (`released`).
 *
 * Where the server does not let the app open Hangul documents
 * (lib/file-viewer/hangul.ts), the editor is not fetched, and a file block
 * draws the name of one as text, beside its download.
 */
import { setFileSource, type FileSource, type FileViewerLink } from '$lib/editor/files.ts';
import type { EditedFile } from '$lib/file-viewer/editing.svelte.ts';
import type { EditLease } from '$lib/file-viewer/lease.svelte.ts';
import { opensInViewer } from '$lib/file-viewer/extensions.ts';
import {
  hangulAllowed,
  hangulRefused,
  isHangulName,
  setHangulSource,
} from '$lib/file-viewer/hangul.ts';
import type { FilePlace, ViewedFile } from '$lib/file-viewer/session.svelte.ts';
import type { VersionsSource } from '$lib/file-viewer/versions.svelte.ts';

import { editorChunk, viewerChunk } from './chunk.svelte.ts';

class Viewing {
  /** The file open, if any. */
  file = $state.raw<ViewedFile | undefined>(undefined);
  /** The versions of the file open, where it was opened with them (a card's attachment). */
  versions = $state.raw<VersionsSource | undefined>(undefined);
  /** The version of the file open that is in the editor, if one is. */
  edited = $state.raw<EditedFile | undefined>(undefined);
  /**
   * Opens a file in the document studio, for a file the viewer does not
   * show (a text file's row); set by the viewer's host where the screen has
   * the studio (a workspace), none elsewhere.
   */
  studio = $state.raw<((place: FilePlace) => void) | undefined>(undefined);
  /** The file's lease, which the editor holds while it is open. */
  lease = $state.raw<EditLease | undefined>(undefined);
  /** The last lease let go of, settled when the server answered or did not. */
  released: Promise<void> = Promise.resolve();
  /** Finds where the focus goes back to. */
  #back: (() => HTMLElement | null) | undefined;
  /** The same, for the viewer closed and not yet gone. */
  #returning: (() => HTMLElement | null) | undefined;
  /** Active container or shared-link scope supplied by the mounted shell, if any. */
  #scopeOf: (() => string | undefined) | undefined;
  /** Scope under which the currently open file was opened. */
  #openedScope: string | undefined;
  /** Incremented whenever the open file is closed, forgotten, or leaves its scope. */
  #turn = 0;

  #isOpen(): boolean {
    return this.file !== undefined;
  }

  #currentScope(): string | undefined {
    return this.#scopeOf ? this.#scopeOf() : `${location.pathname}${location.search}`;
  }

  /**
   * Ties the viewer to the active container/share scope of the mounted shell:
   * blocks in-flight opens and forgets open files whenever the scope locks or changes.
   */
  followScope(readScope: () => string | undefined): void {
    this.#scopeOf = readScope;
    let previousScope = readScope();
    $effect(() => {
      this.#scopeOf = readScope;
      const file = this.file;
      const scope = readScope();
      if (scope !== previousScope) {
        previousScope = scope;
        this.#turn += 1;
      }
      if (!file) return;
      if (!scope || (this.#openedScope !== undefined && this.#openedScope !== scope)) {
        this.forget();
      }
    });
    $effect(() => () => {
      if (this.#scopeOf === readScope) this.#scopeOf = undefined;
    });
  }

  /**
   * Opens the viewer on a file once it has arrived; says whether the viewer
   * chunk arrived (`false` only when `viewerChunk.load()` failed over the
   * network). When no active scope is open (`!initialScope`) or another file
   * is already open, opening is refused without reporting a network failure
   * (`true`). Any scope transition while loading (`#turn`) cancels the open,
   * including a round-trip lock and unlock (`A -> '' -> A`).
   */
  async open(
    file: ViewedFile,
    back: () => HTMLElement | null,
    versions?: VersionsSource,
  ): Promise<boolean> {
    if (this.#isOpen()) return true;
    const initialScope = this.#currentScope();
    // Locked or unmounted scope: refuse quietly (`false` means chunk fetch failed).
    if (!initialScope) return true;
    const turn = ++this.#turn;
    const arrived = await viewerChunk.load();
    if (
      arrived &&
      turn === this.#turn &&
      this.#currentScope() === initialScope &&
      !this.#isOpen()
    ) {
      this.#openedScope = this.#scopeOf ? initialScope : undefined;
      this.#back = back;
      this.versions = versions;
      this.file = file;
    }
    return arrived;
  }

  /**
   * Opens the editor on a version of the file open, in the viewer's place,
   * once the editor has arrived, with the file's `lease`; says whether it
   * came. The lease is let go of when the editor does not open, as where the
   * server does not let Hangul documents be opened: the editor is then not
   * fetched.
   */
  async edit(edited: EditedFile, lease: EditLease): Promise<boolean> {
    const file = this.file;
    if (!(await hangulAllowed())) {
      this.released = lease.release();
      return false;
    }
    const arrived = await editorChunk.load();
    // Not over a viewer closed, or opened on another file, meanwhile.
    if (arrived && file && this.file === file && this.versions && !this.edited) {
      this.lease = lease;
      this.edited = edited;
    } else {
      this.released = lease.release();
    }
    return arrived;
  }

  /** Closes the editor, and lets its lease go: the viewer shows the file again. */
  endEdit(): void {
    this.#letLeaseGo();
    this.edited = undefined;
  }

  #letLeaseGo(): void {
    if (this.lease) this.released = this.lease.release();
    this.lease = undefined;
  }

  /** Closes the viewer; the focus goes back once it is gone (`returnFocus`). */
  close(): void {
    const back = this.#back;
    this.forget();
    this.#returning = back;
  }

  /** Gives the focus back where the opener says, as the viewer closed goes. */
  returnFocus(): void {
    const back = this.#returning?.();
    this.#returning = undefined;
    if (back?.isConnected) back.focus({ preventScroll: true });
  }

  /** Lets the file go, the focus where it is: the screen it was shown over is gone. */
  forget(): void {
    this.#turn += 1;
    this.#letLeaseGo();
    this.#openedScope = undefined;
    this.file = undefined;
    this.versions = undefined;
    this.edited = undefined;
    this.#back = undefined;
    this.#returning = undefined;
  }
}

export const viewing = new Viewing();

/** How the file blocks of `source`'s bodies open the viewer; none for a source that cannot read bytes. */
export function viewerLinkOf(
  source: Pick<FileSource, 'bytes' | 'scope'>,
): FileViewerLink | undefined {
  const { bytes, scope } = source;
  if (!bytes) return undefined;
  return {
    opens: (details) =>
      opensInViewer(details.name, details.size) && !(isHangulName(details.name) && hangulRefused()),
    open: (fileId, details, back) => {
      // The container shown, whose file it is: where the document studio opens it.
      const containerId = scope?.();
      return viewing.open(
        {
          name: details.name,
          size: details.size,
          // Bytes that cannot be read are the viewer's to tell; the source has reported why.
          read: (signal) => bytes(fileId, signal).catch(() => undefined),
          place: containerId === undefined ? undefined : { containerId, fileId },
        },
        back,
      );
    },
  };
}

/**
 * Gives the bodies shown their files from `source`; their file blocks open the viewer on them.
 * `hangul` says whether Hangul documents are opened (the server's `allowHwpViewer`).
 */
export function setViewedFileSource(source: FileSource, hangul: () => Promise<boolean>): void {
  setHangulSource(hangul);
  setFileSource({ ...source, view: viewerLinkOf(source) });
}
