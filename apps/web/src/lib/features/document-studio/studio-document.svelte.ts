/**
 * One file open in the studio: read as its newest version, edited (as text,
 * or paragraph by paragraph: studio-package.ts), kept as a draft as it is
 * edited (studio-drafts.ts), and saved as the file's new version, written
 * from the version it was read as.
 *
 * When the file got a newer version meanwhile, a save changes nothing of it
 * (`stale`): what was written stays here and in its draft, to be copied out
 * before the newest is opened. Nothing goes up to be refused: the list is
 * read first, and a save pressed again over the same version waits for the
 * newest to be opened. An older version can be shown in the edited one's
 * place, to be read (`older`).
 *
 * A Hangul document is not opened where the server opens none (`hangul.ts`),
 * as the viewer does not: told by its name before anything is fetched, and by
 * what its bytes are once read (one named `.docx` is still one). A document
 * the studio cannot read, however it fails, says so rather than loading for ever.
 */
import { SvelteMap } from 'svelte/reactivity';

import { VIEW_LIMIT_BYTES } from '$lib/file-viewer/extensions.ts';
import { hangulAllowed, isHangulName } from '$lib/file-viewer/hangul.ts';
import { studioKindOf, type StudioKind } from '$lib/file-viewer/studio.ts';
import {
  VersionsList,
  type FileVersion,
  type VersionsSource,
} from '$lib/file-viewer/versions.svelte.ts';
import { createId } from '$lib/logic/wire.ts';
import { isBackendError } from '$lib/state/backend.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

import {
  DraftKeeper,
  draftsOf,
  dropDraft,
  keepDraft,
  pickDrafts,
  type DraftBody,
  type DraftPlace,
  type StudioDraft,
} from './studio-drafts.ts';
import { openPackage, savePackage, type StudioPackage } from './studio-package.ts';
import { studioVersions, writesOnJoin, type StudioFile } from './studio-source.ts';

/** The largest text file edited here, in bytes. */
export const TEXT_LIMIT_BYTES = 5 * 1024 * 1024;

export type OpenStatus =
  | { readonly name: 'loading' }
  | { readonly name: 'ready' }
  | {
      readonly name: 'failed';
      readonly reason:
        | 'missing'
        | 'unreadable'
        | 'unsupported'
        | 'encoding'
        | 'too-large'
        /** A Hangul document, where the server opens none: offered as a download. */
        | 'hangul-off';
    };

export type SaveStatus =
  | { readonly name: 'idle' }
  | { readonly name: 'saving' }
  | { readonly name: 'saved'; readonly version: number }
  /** A newer version than `base` is there: saving over `base` again is refused before it goes. */
  | { readonly name: 'stale'; readonly base: number }
  | { readonly name: 'failed'; readonly reason: 'export' | 'too-large' | 'upload' | 'refused' };

/** What a version holds, read: its text, or its paragraphs. */
export interface ReadVersion {
  readonly version: number;
  readonly text: string;
  readonly document: StudioPackage | undefined;
}

const encoder = new TextEncoder();
const MIME: Record<string, string> = {
  docx: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
  hwpx: 'application/hwp+zip',
};

export class StudioDocument {
  status = $state.raw<OpenStatus>({ name: 'loading' });
  saving = $state.raw<SaveStatus>({ name: 'idle' });
  name = $state('');
  canWrite = $state(false);
  /** The version edited: read, then each one saved here. */
  base = $state(0);
  /** A text file's text, as read or saved, and as edited. */
  original = $state('');
  text = $state('');
  /** A Word or Hangul document as read or saved; its paragraphs as edited, by index. */
  document = $state.raw<StudioPackage>();
  readonly edits = new SvelteMap<number, string>();
  /** A draft offered back, one written from an older version, and whether one was taken back. */
  offer = $state.raw<StudioDraft>();
  conflict = $state.raw<StudioDraft>();
  restored = $state(false);
  /** An older version shown, to be read. */
  older = $state.raw<ReadVersion>();
  /** A draft could not be kept (the browser's storage is full). */
  unkept = $state(false);

  readonly file: StudioFile;
  readonly source: VersionsSource | undefined;
  readonly list: VersionsList | undefined;
  readonly #workspace: Workspace;
  readonly #place: DraftPlace | undefined;
  /** This open document, as its drafts name it: what it saves forgets its own draft alone. */
  readonly #writer = createId('none');
  readonly #keeper = new DraftKeeper(() => {
    this.#keep();
  });
  /** The reader's next write joins the container first (`writesOnJoin`). */
  #joins = false;
  #closed = false;
  /** Counts what was asked to be shown, an older version or the edited one, so a late read is let go. */
  #showing = 0;
  /** Whether `open` ran already: the list reads itself once, made, for the first open alone. */
  #listed = false;

  constructor(workspace: Workspace, file: StudioFile, keepsDrafts: boolean) {
    this.#workspace = workspace;
    this.file = file;
    this.source = studioVersions(workspace, file, {
      canWrite: () => this.canWrite,
      joins: () => this.#joins,
      joined: (canEdit) => {
        [this.#joins, this.canWrite] = [false, canEdit];
      },
    });
    this.list = this.source ? new VersionsList(this.source) : undefined;
    const userId = workspace.me?.id;
    this.#place = keepsDrafts && userId ? { userId, ...file } : undefined;
  }

  get kind(): StudioKind | undefined {
    return studioKindOf(this.name);
  }

  /** There are changes not saved. */
  get dirty(): boolean {
    if (this.kind === 'text') return this.text !== this.original;
    const blocks = this.document?.blocks ?? [];
    for (const [index, text] of this.edits) if (blocks[index]?.text !== text) return true;
    return false;
  }

  /** What the header says of the document. */
  get badge(): 'saved' | 'editing' | 'restored' {
    if (this.restored && this.dirty) return 'restored';
    return this.dirty ? 'editing' : 'saved';
  }

  /** The paragraph's text as edited. */
  blockText(index: number): string {
    return this.edits.get(index) ?? this.document?.blocks[index]?.text ?? '';
  }

  setBlock(index: number, text: string): void {
    if (this.document?.blocks[index]?.locked) return;
    this.edits.set(index, text);
    this.#changed();
  }

  setText(text: string): void {
    this.text = text;
    this.#changed();
  }

  #changed(): void {
    if (this.saving.name === 'saved' || this.saving.name === 'failed')
      this.saving = { name: 'idle' };
    this.#keeper.schedule();
  }

  #body(): DraftBody {
    if (this.kind === 'text') return { kind: 'text', text: this.text };
    const blocks = this.document?.blocks ?? [];
    const edits = [...this.edits].filter(([index, text]) => blocks[index]?.text !== text);
    return { kind: 'blocks', count: blocks.length, edits };
  }

  /**
   * Keeps what is edited as the draft of `base`, or forgets that draft where nothing is. Not
   * while a draft is offered back and not answered: that one is kept as it is until then.
   */
  #keep(): void {
    const place = this.#place;
    if (!place || this.status.name !== 'ready' || this.offer) return;
    if (!this.dirty) {
      dropDraft(place, this.base, this.#writer);
      return;
    }
    this.unkept = !keepDraft(place, this.base, this.#body(), this.#writer);
  }

  /** Reads the file as its newest version, and what drafts there are of it; never throws. */
  async open(): Promise<void> {
    try {
      await this.#open();
    } catch {
      // Whatever it was (a document made to be too deep to read), it is said, with "Try again".
      if (!this.#closed) this.status = { name: 'failed', reason: 'unreadable' };
    }
  }

  async #open(): Promise<void> {
    this.status = { name: 'loading' };
    // The list's own first read serves the first open only; any later one (a retry after
    // a failure, a reload) reads the list again.
    const listed = this.#listed;
    this.#listed = true;
    const { backend } = this.#workspace;
    const { containerId, fileId } = this.file;
    try {
      const [permissions, details] = await Promise.all([
        backend.myPermissions(containerId),
        backend.fileDetails(containerId, fileId),
      ]);
      this.#joins = !permissions.canEdit && (await writesOnJoin(this.#workspace, containerId));
      this.canWrite = permissions.canEdit || this.#joins;
      this.name = details.name;
    } catch (error) {
      this.status = {
        name: 'failed',
        reason: isBackendError(error) && error.status >= 500 ? 'unreadable' : 'missing',
      };
      return;
    }
    if (!this.kind) {
      this.status = { name: 'failed', reason: 'unsupported' };
      return;
    }
    await (listed ? this.list?.read() : this.list?.first);
    const current = this.list?.current;
    if (!current) {
      this.status = { name: 'failed', reason: 'unreadable' };
      return;
    }
    // Asked each time, as the viewer asks: the server's answer may have changed.
    if (isHangulName(this.name) && !(await hangulAllowed())) {
      if (!this.#closed) this.status = { name: 'failed', reason: 'hangul-off' };
      return;
    }
    const read = await this.#read(current);
    if (this.#closed) return;
    if (typeof read === 'string') {
      this.status = { name: 'failed', reason: read };
      return;
    }
    this.#take(read);
    this.status = { name: 'ready' };
    this.#lookForDrafts();
  }

  /** What a version holds; why it cannot be edited here, where it cannot. */
  async #read(
    version: FileVersion,
  ): Promise<ReadVersion | Extract<OpenStatus, { name: 'failed' }>['reason']> {
    try {
      return await this.#readVersion(version);
    } catch {
      // Not to be read here, whatever the reason (a document nested too deep to walk).
      return 'unreadable';
    }
  }

  async #readVersion(
    version: FileVersion,
  ): Promise<ReadVersion | Extract<OpenStatus, { name: 'failed' }>['reason']> {
    const limit = this.kind === 'text' ? TEXT_LIMIT_BYTES : VIEW_LIMIT_BYTES;
    if (version.size > limit) return 'too-large';
    const blob = await this.source?.bytes(version.version).catch(() => undefined);
    if (!blob) return 'unreadable';
    const bytes = new Uint8Array(await blob.arrayBuffer());
    if (this.kind === 'text') {
      try {
        const text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
        return { version: version.version, text, document: undefined };
      } catch {
        return 'encoding';
      }
    }
    const document = await openPackage(bytes);
    if (!document) return 'unsupported';
    // Asked by what the bytes are, not by the name, as the viewer asks.
    if (document.format === 'hwpx' && !(await hangulAllowed())) return 'hangul-off';
    return { version: version.version, text: '', document };
  }

  #take(read: ReadVersion): void {
    this.base = read.version;
    this.original = read.text;
    this.text = read.text;
    this.document = read.document;
    this.edits.clear();
    this.restored = false;
  }

  #lookForDrafts(): void {
    const place = this.#place;
    if (!place) return;
    const { restore, conflict } = pickDrafts(draftsOf(place), this.base);
    const fits =
      restore?.body.kind === 'text' ||
      (restore?.body.kind === 'blocks' && restore.body.count === this.document?.blocks.length);
    this.offer = fits ? restore : undefined;
    this.conflict = conflict;
  }

  /** Takes the draft offered back. */
  restore(): void {
    const body = this.offer?.body;
    if (!body) return;
    if (body.kind === 'text') this.text = body.text;
    else for (const [index, text] of body.edits) this.setBlock(index, text);
    this.offer = undefined;
    this.restored = true;
    this.#keeper.schedule();
  }

  /** Throws the draft offered back away; what was typed since is kept again. */
  discardOffer(): void {
    if (this.#place) dropDraft(this.#place, this.base);
    this.offer = undefined;
    if (this.dirty) this.#keeper.schedule();
  }

  /** Throws the draft written from an older version away. */
  discardConflict(): void {
    const conflict = this.conflict;
    if (this.#place && conflict) dropDraft(this.#place, conflict.base);
    this.conflict = undefined;
  }

  /** The text of a draft, to be copied out: a text file's, or the paragraphs it changed. */
  draftText(draft: StudioDraft): string {
    const body = draft.body;
    return body.kind === 'text' ? body.text : body.edits.map(([, text]) => text).join('\n\n');
  }

  /** The text of what is edited, to be copied out: a text file's, or every paragraph. */
  wholeText(): string {
    if (this.kind === 'text') return this.text;
    return (this.document?.blocks ?? []).map((_, index) => this.blockText(index)).join('\n');
  }

  async #bytes(): Promise<Uint8Array<ArrayBuffer> | 'export' | 'too-large'> {
    const document = this.document;
    const bytes =
      this.kind === 'text'
        ? encoder.encode(this.text)
        : // eslint-disable-next-line svelte/prefer-svelte-reactivity -- the edits as they are at the save, read once
          document && (await savePackage(document, new Map(this.edits)).catch(() => undefined));
    if (!bytes) return 'export';
    return bytes.byteLength > (this.kind === 'text' ? TEXT_LIMIT_BYTES : VIEW_LIMIT_BYTES)
      ? 'too-large'
      : bytes;
  }

  /** Saves what is edited as the file's new version. */
  async save(): Promise<void> {
    const source = this.source;
    if (!source || !this.canWrite || this.status.name !== 'ready' || this.saving.name === 'saving')
      return;
    // Nothing to save, or an older version shown in its place (the header's button is off too).
    if (!this.dirty || this.older) return;
    // A newer version is there already: saving over this one again would be refused as well,
    // and leave one more file in the container. The banner says what to do.
    if (this.saving.name === 'stale' && this.saving.base === this.base) return;
    this.saving = { name: 'saving' };
    this.#keeper.flush();
    // The version saved from, kept: reopened meanwhile (from the stale banner), `base` moves on,
    // and the server must still refuse a version over one this text was not written from.
    const base = this.base;
    // A newer version found before anything goes up: refused here, and nothing is left behind.
    // (One saved between this read and the save is refused by the server, its file left.)
    await this.list?.read();
    const newest = this.list?.current?.version;
    if (newest !== undefined && newest > base) {
      this.saving = { name: 'stale', base };
      return;
    }
    const text = this.text;
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- the edits saved, to tell those typed since
    const edits = new Map(this.edits);
    const bytes = await this.#bytes();
    if (typeof bytes === 'string') {
      this.saving = { name: 'failed', reason: bytes };
      return;
    }
    const extension = /\.([^.]+)$/.exec(this.name)?.[1]?.toLowerCase() ?? '';
    const file = new File([bytes], this.name, { type: MIME[extension] ?? 'text/plain' });
    const upload = await source.upload(file).catch(() => undefined);
    if (!upload || upload === 'stopped') {
      this.saving = { name: 'failed', reason: 'upload' };
      return;
    }
    let version: FileVersion;
    try {
      version = await source.add(base, upload);
    } catch (error) {
      this.saving =
        source.refusalOf(error) === 'stale'
          ? { name: 'stale', base }
          : { name: 'failed', reason: 'refused' };
      return;
    }
    await this.#saved(version, base, bytes, text, edits);
  }

  /**
   * The save went through: what was saved is what is read now, and what was
   * typed meanwhile stays. The draft of the version saved over goes where this
   * document kept it last (another tab's stays); one written from an older
   * version (a conflict) stays until it is thrown away.
   */
  async #saved(
    version: FileVersion,
    base: number,
    bytes: Uint8Array,
    text: string,
    edits: ReadonlyMap<number, string>,
  ): Promise<void> {
    if (this.#place) dropDraft(this.#place, base, this.#writer);
    const document =
      this.kind === 'text' ? undefined : await openPackage(bytes).catch(() => undefined);
    if (this.kind !== 'text' && !document) {
      // Saved, but not to be read back here: the newest version is opened from the server.
      this.saving = { name: 'saved', version: version.version };
      await this.open();
      return;
    }
    const typed = [...this.edits].filter(([index, value]) => edits.get(index) !== value);
    const current = this.text;
    this.#take({ version: version.version, text, document });
    this.text = current;
    for (const [index, value] of typed) this.edits.set(index, value);
    this.offer = undefined;
    this.saving = { name: 'saved', version: version.version };
    // What was typed while it saved is kept as a draft of the version saved: at once where the
    // tab was closed meanwhile (the page lets go of a closed document, unflushed, as it goes).
    if (this.dirty && this.#closed) this.#keep();
    else if (this.dirty) this.#keeper.schedule();
    void this.list?.read();
  }

  /** Opens the newest version again, leaving what was edited here (its draft stays to be copied). */
  async reload(): Promise<void> {
    this.#keeper.flush();
    this.saving = { name: 'idle' };
    this.#showing += 1;
    this.older = undefined;
    await this.open();
  }

  /**
   * Shows an older version in the edited one's place, to be read; none goes
   * back. Only the last asked for is shown: one read late, after another was
   * asked for (or the edited one again), is let go.
   */
  async showVersion(version: FileVersion | undefined): Promise<boolean> {
    const turn = (this.#showing += 1);
    if (!version || version.version === this.base) {
      this.older = undefined;
      return true;
    }
    const read = await this.#read(version);
    if (typeof read === 'string' || this.#closed || turn !== this.#showing) return false;
    this.older = read;
    return true;
  }

  /** The file got a version written in the list (gone back to one): read it, unless edits wait. */
  async written(): Promise<void> {
    if (this.#closed) return;
    if (this.dirty) this.saving = { name: 'stale', base: this.base };
    else await this.reload();
  }

  /** Keeps a draft waiting, and stops. */
  close(): void {
    this.#keeper.flush();
    this.#closed = true;
  }

  /** Keeps a draft waiting at once (the page goes). */
  flush(): void {
    this.#keeper.flush();
  }
}
