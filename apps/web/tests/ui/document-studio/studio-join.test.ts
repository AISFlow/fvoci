/**
 * A file of an open board or wiki the reader is no member of, open in the
 * studio over the backend in memory: written as the board and the wiki write
 * it, where its least role edits; its first write joins it before anything
 * goes up, once, and a save refused before it goes joins nothing. Where its
 * least role does not edit, it is read only.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { StudioDocument } from '$lib/features/document-studio/studio-document.svelte.ts';
import type { MemberRole } from '$lib/logic/wire.ts';

import { setup } from '../../state/support.ts';

beforeEach(() => {
  localStorage.clear();
});

type Made = ReturnType<typeof setup>;

/** The seed's board, open and left by the reader, with `notes.md` in it. */
async function boardFile(made: Made, minimumRole?: MemberRole): Promise<string> {
  const first = made.workspace.containers.find((container) => container.kind === 'board');
  const stored = first && made.world.containers.get(first.id);
  if (!first || !stored) throw new Error('the seed has no board');
  made.world.containers.set(first.id, {
    ...stored,
    visibility: 'open',
    ...(minimumRole === undefined ? {} : { minimumRole }),
  });
  const readerId = made.workspace.me?.id;
  made.world.members.set(
    first.id,
    (made.world.members.get(first.id) ?? []).filter((member) => member.userId !== readerId),
  );
  return first.id;
}

/** An open wiki somebody else made, with `notes.md` in it. */
async function wikiFile(made: Made): Promise<string> {
  const wiki = await made.other.wiki.createWiki(made.world.workspace.id, {
    title: 'Handbook',
    visibility: 'open',
  });
  return wiki.id;
}

/** The file opened in the studio, and the writes it sends from then on, in order. */
async function opened(place: (made: Made) => Promise<string>) {
  const made = setup();
  await made.workspace.load();
  const containerId = await place(made);
  const { fileId } = await made.other.upload(containerId, new File(['# Notes\n'], 'notes.md'));
  const doc = new StudioDocument(made.workspace, { containerId, fileId }, true);
  await doc.open();
  const sent: string[] = [];
  const record = <T extends object>(target: T, method: keyof T & string) => {
    const real = (target[method] as (...args: unknown[]) => unknown).bind(target);
    vi.spyOn(target, method as never).mockImplementation(((...args: unknown[]) => {
      sent.push(method);
      return real(...args);
    }) as never);
  };
  record(made.backend, 'joinContainer');
  record(made.backend, 'upload');
  record(made.backend.fileVersions, 'add');
  record(made.backend.fileVersions, 'restore');
  const readerId = made.workspace.me?.id;
  const roles = () =>
    (made.world.members.get(containerId) ?? [])
      .filter((member) => member.userId === readerId)
      .map((member) => member.role);
  return { made, doc, sent, roles, containerId, fileId };
}

describe('a file of an open container the reader is no member of', () => {
  it.each([
    { container: 'board', place: (made: Made) => boardFile(made) },
    { container: 'wiki', place: wikiFile },
  ])(
    'of a $container whose least role edits: edited, and its save joins it first',
    async ({ place }) => {
      const { doc, sent, roles } = await opened(place);
      expect(doc.status).toEqual({ name: 'ready' });
      // Written as the container writes it: nothing is joined by opening it.
      expect([doc.canWrite, doc.source?.canWrite]).toEqual([true, true]);
      expect(roles()).toEqual([]);

      doc.setText('# Notes\n\nmine\n');
      await doc.save();
      expect(doc.saving).toEqual({ name: 'saved', version: 2 });
      expect(sent).toEqual(['joinContainer', 'upload', 'add']);
      expect(roles()).toEqual(['editor']);
      expect(doc.canWrite).toBe(true);

      // Joined, the next save joins nothing.
      doc.setText('# Notes\n\nmine, and more\n');
      await doc.save();
      expect(doc.saving).toEqual({ name: 'saved', version: 3 });
      expect(sent).toEqual(['joinContainer', 'upload', 'add', 'upload', 'add']);
    },
  );

  it('gone back to an older version from its list: joined first', async () => {
    const { made, doc, sent, roles, containerId, fileId } = await opened((one) => boardFile(one));
    const theirs = await made.other.upload(containerId, new File(['theirs'], 'notes.md'));
    await made.other.fileVersions.add(containerId, fileId, 1, theirs);
    await doc.list?.read();
    const first = doc.list?.versions.find((version) => version.version === 1);
    if (!first) throw new Error('no first version');
    expect(await doc.list?.restore(first)).toMatchObject({ version: 3 });
    expect(sent).toEqual(['joinContainer', 'restore']);
    expect(roles()).toEqual(['editor']);
  });

  it('refused before anything goes up (a newer version is there) joins nothing', async () => {
    const { made, doc, sent, roles, containerId, fileId } = await opened((one) => boardFile(one));
    const theirs = await made.other.upload(containerId, new File(['theirs'], 'notes.md'));
    await made.other.fileVersions.add(containerId, fileId, 1, theirs);
    doc.setText('# Notes\n\nmine\n');
    await doc.save();
    expect(doc.saving).toEqual({ name: 'stale', base: 1 });
    expect(sent).toEqual([]);
    expect(roles()).toEqual([]);
  });

  it.each(['viewer', 'commenter'] as const)(
    'whose least role is %s: read only, and nothing is joined',
    async (minimumRole) => {
      const { doc, sent, roles } = await opened((made) => boardFile(made, minimumRole));
      expect(doc.status).toEqual({ name: 'ready' });
      expect([doc.canWrite, doc.source?.canWrite]).toEqual([false, false]);
      doc.setText('# Notes\n\nmine\n');
      await doc.save();
      expect(doc.saving).toEqual({ name: 'idle' });
      expect(sent).toEqual([]);
      expect(roles()).toEqual([]);
    },
  );
});
