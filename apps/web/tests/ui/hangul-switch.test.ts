/**
 * The server's switch of Hangul documents (`allowHwpViewer`,
 * lib/file-viewer/hangul.ts) where a file is opened from: a file block draws
 * the name of a Hangul document as a way into the viewer only where the viewer
 * would show it, and the editor is not fetched for one where it is off. An
 * answer that could not be read is taken as off; until the app names where
 * the answer comes from, Hangul documents are opened.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { editorChunk } from '$lib/components/file-viewer/chunk.svelte.ts';
import { viewerLinkOf, viewing } from '$lib/components/file-viewer/viewing.svelte.ts';
import type { EditedFile } from '$lib/file-viewer/editing.svelte.ts';
import {
  hangulAllowed,
  hangulRefused,
  isHangulName,
  setHangulSource,
} from '$lib/file-viewer/hangul.ts';
import type { EditLease } from '$lib/file-viewer/lease.svelte.ts';

afterEach(() => {
  setHangulSource(() => Promise.resolve(true));
  viewing.forget();
  vi.restoreAllMocks();
});

const link = viewerLinkOf({ bytes: () => Promise.resolve(new Blob(['%PDF'])) });
const opens = (name: string): boolean | undefined => link?.opens({ name, size: 2048 });

describe('the switch of Hangul documents', () => {
  it('names a Hangul document by its extension, in any letter case', () => {
    expect(['a.hwp', 'a.HWPX', '보고서.Hwp'].map(isHangulName)).toEqual([true, true, true]);
    expect(['a.pdf', 'a.hwp.pdf', 'hwp', 'a.hwpxx'].map(isHangulName)).toEqual([
      false,
      false,
      false,
      false,
    ]);
  });

  it('opens Hangul documents until the app names where the answer comes from', async () => {
    expect(await hangulAllowed()).toBe(true);
    expect(hangulRefused()).toBe(false);
    expect([opens('report.hwp'), opens('report.hwpx'), opens('report.pdf')]).toEqual([
      true,
      true,
      true,
    ]);
  });

  it('draws the name of a Hangul document as text once the server said no; other files open', async () => {
    const asked = vi.fn(() => Promise.resolve(false));
    setHangulSource(asked);
    await vi.waitFor(() => {
      expect(hangulRefused()).toBe(true);
    });
    expect(asked).toHaveBeenCalledOnce();
    expect([opens('report.hwp'), opens('REPORT.HWPX'), opens('report.pdf')]).toEqual([
      false,
      false,
      true,
    ]);
  });

  it('takes an answer that could not be read as no, and asks again the next time', async () => {
    setHangulSource(() => Promise.reject(new Error('gone')));
    expect(await hangulAllowed()).toBe(false);
    // Nothing was said: the names are drawn as they were.
    expect(hangulRefused()).toBe(false);

    const asked = vi
      .fn<() => Promise<boolean>>()
      .mockRejectedValueOnce(new Error('gone'))
      .mockResolvedValue(true);
    setHangulSource(asked);
    expect(await hangulAllowed()).toBe(true);
    expect(asked).toHaveBeenCalledTimes(2);
  });

  it('does not fetch the editor where Hangul documents are not opened, and lets the lease go', async () => {
    setHangulSource(() => Promise.resolve(false));
    const load = vi.spyOn(editorChunk, 'load');
    const release = vi.fn(() => Promise.resolve());
    const lease = { release } as Partial<EditLease> as EditLease;
    const edited: EditedFile = {
      name: 'report.hwpx',
      format: 'hwpx',
      bytes: new ArrayBuffer(8),
      version: 1,
    };
    expect(await viewing.edit(edited, lease)).toBe(false);
    expect(load).not.toHaveBeenCalled();
    expect(release).toHaveBeenCalledOnce();
    expect(viewing.edited).toBeUndefined();
  });
});
