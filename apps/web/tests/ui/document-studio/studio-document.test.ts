/**
 * A document open in the studio, over the backend in memory: saved as a new
 * version; refused over a newer one without leaving a file behind, and not
 * sent again; the newest opened again; a draft offered back kept until it is
 * answered; another tab's draft of the same file left where one saves or
 * types back; a Hangul document where the server opens none; a document
 * nested too deep for a walk that recurses.
 */
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { setHangulSource } from '$lib/file-viewer/hangul.ts';
import { StudioDocument } from '$lib/features/document-studio/studio-document.svelte.ts';
import { draftsOf, keepDraft } from '$lib/features/document-studio/studio-drafts.ts';
import { BackendError } from '$lib/state/backend.ts';
import type { MemoryBackend } from '$lib/state/memory/backend.ts';

import { setup } from '../../state/support.ts';
import { hangulDocument, wordDocument, wordDocumentOf } from '../../support/studio-files.ts';

beforeEach(() => {
  localStorage.clear();
});

afterEach(() => {
  setHangulSource(() => Promise.resolve(true));
});

const bytesOf = (value: string | Uint8Array<ArrayBuffer>): BlobPart => value;

async function opened(name: string, bytes: string | Uint8Array<ArrayBuffer>) {
  const made = setup();
  await made.workspace.load();
  const board = made.workspace.containers.find((container) => container.kind === 'board');
  if (!board) throw new Error('the seed has no board');
  const { fileId } = await made.backend.upload(board.id, new File([bytesOf(bytes)], name));
  const file = { containerId: board.id, fileId };
  const doc = new StudioDocument(made.workspace, file, true);
  await doc.open();
  const userId = made.workspace.me?.id ?? '';
  return { ...made, file, doc, place: { userId, ...file } };
}

/** Another writer saves a version over `base`. */
async function writeOver(
  backend: MemoryBackend,
  file: { containerId: string; fileId: string },
  base: number,
  text: string,
): Promise<void> {
  const uploaded = await backend.upload(file.containerId, new File([text], 'notes.md'));
  await backend.fileVersions.add(file.containerId, file.fileId, base, uploaded);
}

const filesIn = async (backend: MemoryBackend, containerId: string): Promise<number> =>
  (await backend.fileVersions.listFiles(containerId)).length;

describe('a document saved', () => {
  it('is saved as the next version, and its draft goes', async () => {
    const { doc, backend, file, place } = await opened('notes.md', '# Notes\n');
    expect(doc.status).toEqual({ name: 'ready' });
    doc.setText('# Notes\n\nmore\n');
    doc.flush();
    await doc.save();
    expect(doc.saving).toEqual({ name: 'saved', version: 2 });
    expect(doc.base).toBe(2);
    expect(doc.dirty).toBe(false);
    expect(draftsOf(place)).toEqual([]);
    const versions = await backend.fileVersions.list(file.containerId, file.fileId);
    expect(versions.map((version) => version.version)).toEqual([2, 1]);
  });

  it('over a newer version is refused before anything goes up, and pressed again sends nothing', async () => {
    const { doc, backend, file, place } = await opened('notes.md', '# Notes\n');
    doc.setText('# Notes\n\nmine\n');
    await writeOver(backend, file, 1, '# Notes\n\ntheirs\n');
    const before = await filesIn(backend, file.containerId);
    await doc.save();
    expect(doc.saving).toEqual({ name: 'stale', base: 1 });
    await doc.save();
    await doc.save();
    expect(doc.saving).toEqual({ name: 'stale', base: 1 });
    expect(await filesIn(backend, file.containerId)).toBe(before);
    // What was typed stays here and in its draft.
    expect(doc.text).toBe('# Notes\n\nmine\n');
    expect(draftsOf(place).map((draft) => draft.base)).toEqual([1]);
  });

  it('refused by the server (a version written after the list was read) is not sent again', async () => {
    const { doc, backend, file } = await opened('notes.md', '# Notes\n');
    doc.setText('# Notes\n\nmine\n');
    await writeOver(backend, file, 1, '# Notes\n\ntheirs\n');
    const before = await filesIn(backend, file.containerId);
    // The list is not read this time: the save goes up, and the server refuses it.
    backend.failNext('fileVersions', new BackendError(503, { detail: 'not now' }));
    await doc.save();
    expect(doc.saving).toEqual({ name: 'stale', base: 1 });
    expect(await filesIn(backend, file.containerId)).toBe(before + 1);
    await doc.save();
    doc.setText('# Notes\n\nmine, and more\n');
    await doc.save();
    expect(await filesIn(backend, file.containerId)).toBe(before + 1);
  });

  it('opens the newest version again; what was written stays as a draft in conflict', async () => {
    const { doc, backend, file } = await opened('notes.md', '# Notes\n');
    doc.setText('# Notes\n\nmine\n');
    await writeOver(backend, file, 1, '# Notes\n\ntheirs\n');
    await doc.save();
    await doc.reload();
    expect(doc.status).toEqual({ name: 'ready' });
    expect(doc.saving).toEqual({ name: 'idle' });
    expect(doc.base).toBe(2);
    expect(doc.text).toBe('# Notes\n\ntheirs\n');
    expect(doc.dirty).toBe(false);
    expect(doc.conflict?.base).toBe(1);
    expect(doc.conflict && doc.draftText(doc.conflict)).toBe('# Notes\n\nmine\n');
  });
});

describe('a draft offered back', () => {
  it('is kept as it was while its offer is not answered; answered, what was typed is kept', async () => {
    const made = setup();
    await made.workspace.load();
    const board = made.workspace.containers.find((container) => container.kind === 'board');
    if (!board) throw new Error('the seed has no board');
    const { fileId } = await made.backend.upload(board.id, new File(['# Offer\n'], 'offer.md'));
    const place = { userId: made.workspace.me?.id ?? '', containerId: board.id, fileId };
    keepDraft(place, 1, { kind: 'text', text: '# Offer\n\nyesterday\n' }, '', 1);
    const doc = new StudioDocument(made.workspace, { containerId: board.id, fileId }, true);
    await doc.open();
    expect(doc.offer?.body).toEqual({ kind: 'text', text: '# Offer\n\nyesterday\n' });
    doc.setText('# Offer\n\nx\n');
    doc.flush();
    doc.close();
    const kept = () => draftsOf(place).map((draft) => draft.body);
    expect(kept()).toEqual([{ kind: 'text', text: '# Offer\n\nyesterday\n' }]);
    // Typed back to what was read: the offer is still kept.
    const again = new StudioDocument(made.workspace, { containerId: board.id, fileId }, true);
    await again.open();
    again.setText('# Offer\n\ny\n');
    again.setText('# Offer\n');
    again.flush();
    expect(kept()).toEqual([{ kind: 'text', text: '# Offer\n\nyesterday\n' }]);
    // Thrown away: what is typed now is kept in its place.
    again.setText('# Offer\n\ntoday\n');
    again.discardOffer();
    again.flush();
    expect(kept()).toEqual([{ kind: 'text', text: '# Offer\n\ntoday\n' }]);
    again.close();
  });
});

describe('the same file open in two tabs', () => {
  /** A second tab's document of the file, over the same browser's storage. */
  async function twoTabs() {
    const one = await opened('notes.md', '# Notes\n');
    const other = new StudioDocument(one.workspace, one.file, true);
    await other.open();
    const kept = () => draftsOf(one.place).map((draft) => [draft.base, draft.body]);
    return { ...one, other, kept };
  }

  it("saved in one, leaves the other's draft, found in conflict there once opened again", async () => {
    const { doc, other, kept } = await twoTabs();
    doc.setText('# Notes\n\nmine\n');
    doc.flush();
    // The other tab keeps its draft last: the draft of version 1 is its own.
    other.setText('# Notes\n\ntheirs\n');
    other.flush();
    await doc.save();
    expect(doc.saving).toEqual({ name: 'saved', version: 2 });
    expect(kept()).toEqual([[1, { kind: 'text', text: '# Notes\n\ntheirs\n' }]]);
    // Its own save is refused over the newer version; opened again, its draft is there to copy.
    await other.save();
    expect(other.saving).toEqual({ name: 'stale', base: 1 });
    await other.reload();
    expect(other.base).toBe(2);
    expect(other.conflict && other.draftText(other.conflict)).toBe('# Notes\n\ntheirs\n');
  });

  it('typed back to what was read in one, forgets its own draft alone', async () => {
    const { doc, other, kept } = await twoTabs();
    doc.setText('# Notes\n\nmine\n');
    doc.flush();
    other.setText('# Notes\n\ntheirs\n');
    other.flush();
    doc.setText('# Notes\n');
    doc.flush();
    expect(kept()).toEqual([[1, { kind: 'text', text: '# Notes\n\ntheirs\n' }]]);
    other.setText('# Notes\n');
    other.flush();
    expect(kept()).toEqual([]);
  });

  it('saved over a draft offered back and not answered, leaves that draft to be copied out', async () => {
    const made = setup();
    await made.workspace.load();
    const board = made.workspace.containers.find((container) => container.kind === 'board');
    if (!board) throw new Error('the seed has no board');
    const { fileId } = await made.backend.upload(board.id, new File(['# Notes\n'], 'notes.md'));
    const file = { containerId: board.id, fileId };
    const place = { userId: made.workspace.me?.id ?? '', ...file };
    // Kept by another tab, still open or closed: which, this one cannot tell.
    keepDraft(place, 1, { kind: 'text', text: '# Notes\n\ntheirs\n' }, 'b', 1);
    const doc = new StudioDocument(made.workspace, file, true);
    await doc.open();
    expect(doc.offer?.writer).toBe('b');
    doc.setText('# Notes\n\nmine\n');
    await doc.save();
    expect(doc.saving).toEqual({ name: 'saved', version: 2 });
    const again = new StudioDocument(made.workspace, file, true);
    await again.open();
    expect(again.conflict && again.draftText(again.conflict)).toBe('# Notes\n\ntheirs\n');
  });
});

describe('a document the studio does not open', () => {
  it('is a Hangul one where the server opens none; a Word one opens', async () => {
    setHangulSource(() => Promise.resolve(false));
    const hangul = await opened('report.hwpx', hangulDocument('꺼짐'));
    expect(hangul.doc.status).toEqual({ name: 'failed', reason: 'hangul-off' });
    expect(hangul.doc.list?.current?.version).toBe(1);
    const word = await opened('report.docx', wordDocument('Opened'));
    expect(word.doc.status).toEqual({ name: 'ready' });
  });

  it('is a Hangul one by its bytes, though named as a Word one, where the server opens none', async () => {
    setHangulSource(() => Promise.resolve(false));
    const renamed = await opened('renamed.docx', hangulDocument('꺼짐'));
    expect(renamed.doc.status).toEqual({ name: 'failed', reason: 'hangul-off' });
    expect(renamed.doc.document).toBeUndefined();
    setHangulSource(() => Promise.resolve(true));
    await renamed.doc.reload();
    expect(renamed.doc.status).toEqual({ name: 'ready' });
    expect(renamed.doc.document?.format).toBe('hwpx');
  });

  it('nested deeper than a walk that recurses could go: read, not loading for ever', async () => {
    const depth = 20_000;
    const deep = `${'<w:x>'.repeat(depth)}<w:p><w:r><w:t>deep</w:t></w:r></w:p>${'</w:x>'.repeat(depth)}`;
    const { doc } = await opened(
      'deep.docx',
      wordDocumentOf(`${deep}<w:p><w:r><w:t>flat</w:t></w:r></w:p>`),
    );
    expect(doc.status).toEqual({ name: 'ready' });
    expect(doc.document?.blocks.map((block) => block.text)).toEqual(['flat']);
  });
});
