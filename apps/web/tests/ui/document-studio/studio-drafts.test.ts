/** The studio's drafts: kept on this browser by reader, file and version, offered back or in conflict. */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { STUDIO_KEYS } from '$lib/file-viewer/studio.ts';
import {
  DRAFT_DELAY,
  DRAFT_TEXT_LIMIT,
  DraftKeeper,
  draftsOf,
  dropDraft,
  keepDraft,
  keeps,
  pickDrafts,
} from '$lib/features/document-studio/studio-drafts.ts';

import { forgetStudioDrafts, forgetUnscoped, forgetUser } from '../../../src/app/last-workspace.ts';

const PLACE = { userId: 'u1', containerId: 'b1', fileId: 'f1' };

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
});

describe('keeping drafts', () => {
  it('keeps a draft by version and reads the newest first', () => {
    expect(keepDraft(PLACE, 2, { kind: 'text', text: 'two' }, 'a', 20)).toBe(true);
    const blocks = { kind: 'blocks', count: 4, edits: [[1, 'x']] } as const;
    expect(keepDraft(PLACE, 3, blocks, 'a', 30)).toBe(true);
    expect(draftsOf(PLACE)).toEqual([
      { base: 3, savedAt: 30, writer: 'a', body: blocks },
      { base: 2, savedAt: 20, writer: 'a', body: { kind: 'text', text: 'two' } },
    ]);
  });

  it('keeps one draft per version: a later one takes its place, whoever kept it', () => {
    keepDraft(PLACE, 2, { kind: 'text', text: 'first' }, 'a', 1);
    keepDraft(PLACE, 2, { kind: 'text', text: 'second' }, 'b', 2);
    expect(draftsOf(PLACE)).toEqual([
      { base: 2, savedAt: 2, writer: 'b', body: { kind: 'text', text: 'second' } },
    ]);
  });

  it('forgets a draft for the writer who kept it last, and for no other', () => {
    keepDraft(PLACE, 2, { kind: 'text', text: 'theirs' }, 'b');
    dropDraft(PLACE, 2, 'a');
    expect(draftsOf(PLACE).map((draft) => draft.writer)).toEqual(['b']);
    dropDraft(PLACE, 2, 'b');
    expect(draftsOf(PLACE)).toEqual([]);
    // One kept with no writer (before drafts said theirs) is read as nobody's.
    localStorage.setItem(
      `${STUDIO_KEYS}draft:u1:b1:f1:3`,
      JSON.stringify({ base: 3, savedAt: 1, body: { kind: 'text', text: 'old' } }),
    );
    expect(draftsOf(PLACE).map((draft) => draft.writer)).toEqual(['']);
    dropDraft(PLACE, 3, 'a');
    expect(draftsOf(PLACE)).toHaveLength(1);
    dropDraft(PLACE, 3);
    expect(draftsOf(PLACE)).toEqual([]);
  });

  it("never reads another reader's or another file's draft", () => {
    keepDraft(PLACE, 1, { kind: 'text', text: 'mine' });
    expect(draftsOf({ ...PLACE, userId: 'u2' })).toEqual([]);
    expect(draftsOf({ ...PLACE, fileId: 'f2' })).toEqual([]);
    expect(draftsOf({ ...PLACE, containerId: 'b2' })).toEqual([]);
    // A file whose identifier starts with another's is not that one.
    expect(draftsOf({ ...PLACE, fileId: 'f' })).toEqual([]);
  });

  it('keeps nothing past the limit, and reads nothing malformed', () => {
    expect(keepDraft(PLACE, 1, { kind: 'text', text: 'x'.repeat(DRAFT_TEXT_LIMIT + 1) })).toBe(
      false,
    );
    expect(draftsOf(PLACE)).toEqual([]);
    const key = `${STUDIO_KEYS}draft:u1:b1:f1:`;
    localStorage.setItem(`${key}4`, '{not json');
    localStorage.setItem(`${key}5`, JSON.stringify({ base: 5, savedAt: 1, body: { kind: 'x' } }));
    localStorage.setItem(
      `${key}6`,
      JSON.stringify({ base: 7, savedAt: 1, body: { kind: 'text', text: '' } }),
    );
    expect(draftsOf(PLACE)).toEqual([]);
  });

  it("forgets one version's draft, and nothing of other versions or files", () => {
    keepDraft(PLACE, 1, { kind: 'text', text: 'one' });
    keepDraft(PLACE, 2, { kind: 'text', text: 'two' });
    keepDraft({ ...PLACE, fileId: 'f2' }, 2, { kind: 'text', text: 'other' });
    dropDraft(PLACE, 2);
    expect(draftsOf(PLACE).map((draft) => draft.base)).toEqual([1]);
    expect(draftsOf({ ...PLACE, fileId: 'f2' })).toHaveLength(1);
  });

  it('outlives a session that ends by itself (401); the tabs go', () => {
    keepDraft(PLACE, 1, { kind: 'text', text: 'one' });
    sessionStorage.setItem(`${STUDIO_KEYS}tabs:u1:w1`, '[]');
    localStorage.setItem('unrelated', 'kept');
    forgetUnscoped();
    expect(draftsOf(PLACE).map((draft) => [draft.base, draft.body])).toEqual([
      [1, { kind: 'text', text: 'one' }],
    ]);
    expect(sessionStorage.getItem(`${STUDIO_KEYS}tabs:u1:w1`)).toBeNull();
    expect(localStorage.getItem('unrelated')).toBe('kept');
  });

  it('is forgotten on signing out, and on account deletion', () => {
    keepDraft(PLACE, 1, { kind: 'text', text: 'one' });
    keepDraft({ ...PLACE, userId: 'u2' }, 1, { kind: 'text', text: 'theirs' });
    localStorage.setItem('unrelated', 'kept');
    forgetStudioDrafts();
    expect(draftsOf(PLACE)).toEqual([]);
    expect(draftsOf({ ...PLACE, userId: 'u2' })).toEqual([]);
    expect(localStorage.getItem('unrelated')).toBe('kept');
    keepDraft(PLACE, 1, { kind: 'text', text: 'one' });
    keepDraft({ ...PLACE, userId: 'u2' }, 1, { kind: 'text', text: 'theirs' });
    forgetUser('u1');
    expect(draftsOf(PLACE)).toEqual([]);
    expect(draftsOf({ ...PLACE, userId: 'u2' })).toHaveLength(1);
  });

  it('of anyone else is forgotten once a reader signs in', () => {
    keepDraft(PLACE, 1, { kind: 'text', text: 'mine' });
    keepDraft({ ...PLACE, userId: 'u2' }, 1, { kind: 'text', text: 'theirs' });
    // A user whose identifier starts with the reader's is someone else.
    keepDraft({ ...PLACE, userId: 'u10' }, 1, { kind: 'text', text: 'also theirs' });
    forgetStudioDrafts('u1');
    expect(draftsOf(PLACE)).toHaveLength(1);
    expect(draftsOf({ ...PLACE, userId: 'u2' })).toEqual([]);
    expect(draftsOf({ ...PLACE, userId: 'u10' })).toEqual([]);
  });
});

describe('what drafts come to', () => {
  const draft = (base: number) => ({
    base,
    savedAt: base,
    writer: '',
    body: { kind: 'text', text: `${base}` } as const,
  });

  it('offers back the draft of the current version, and names an older one a conflict', () => {
    expect(pickDrafts([draft(3), draft(2), draft(1)], 3)).toEqual({
      restore: draft(3),
      conflict: draft(2),
    });
    expect(pickDrafts([draft(2)], 3)).toEqual({ restore: undefined, conflict: draft(2) });
    expect(pickDrafts([draft(3)], 3)).toEqual({ restore: draft(3), conflict: undefined });
    expect(pickDrafts([], 3)).toEqual({ restore: undefined, conflict: undefined });
  });

  it('keeps no draft of a diary, of the own space, or of a container not known', () => {
    expect(keeps({ kind: 'board' }, false)).toBe(true);
    expect(keeps({ kind: 'wiki' }, false)).toBe(true);
    expect(keeps({ kind: 'diary' }, false)).toBe(false);
    expect(keeps({ kind: 'board' }, true)).toBe(false);
    expect(keeps(undefined, false)).toBe(false);
  });
});

describe('the draft keeper', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('writes once changes rest, at once when flushed, and not after a cancel', () => {
    const write = vi.fn();
    const keeper = new DraftKeeper(write);
    keeper.schedule();
    vi.advanceTimersByTime(DRAFT_DELAY - 1);
    keeper.schedule();
    vi.advanceTimersByTime(DRAFT_DELAY - 1);
    expect(write).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(write).toHaveBeenCalledTimes(1);

    keeper.schedule();
    keeper.flush();
    expect(write).toHaveBeenCalledTimes(2);
    keeper.flush();
    expect(write).toHaveBeenCalledTimes(2);

    keeper.schedule();
    keeper.cancel();
    vi.advanceTimersByTime(DRAFT_DELAY * 2);
    expect(write).toHaveBeenCalledTimes(2);
  });
});
