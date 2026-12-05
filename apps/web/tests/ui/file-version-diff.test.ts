/**
 * Tests for the lazy-loaded file version diff trigger in `FileVersions.svelte`
 * and `FileVersionDiffDialog.svelte`: document-extension gating, accessible
 * added/removed/context rendering, arbitrary version selection & swap,
 * truncated/empty/unsupported/error states, and stale-response cancellation
 * via AbortController + generation tokens.
 */
import { deflateRawSync } from 'node:zlib';

import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import FileVersionDiffDialog from '$lib/components/file-viewer/FileVersionDiffDialog.svelte';
import FileVersions from '$lib/components/file-viewer/FileVersions.svelte';
import {
  VersionsList,
  type FileVersion,
  type FileVersionDiff,
  type VersionsSource,
  type WriteRefusal,
} from '$lib/file-viewer/versions.svelte.ts';
import { extractMemoryDocumentText } from '$lib/state/memory/file-versions-diff.ts';

const version = (number: number, more: Partial<FileVersion> = {}): FileVersion => ({
  version: number,
  createdAt: Date.UTC(2026, 0, number, 12),
  createdBy: 'u1',
  size: 1024 * number,
  isCurrent: false,
  restoredFrom: null,
  ...more,
});

const SAMPLE_VERSIONS: FileVersion[] = [version(3, { isCurrent: true }), version(2), version(1)];

const SAMPLE_DIFF: FileVersionDiff = {
  fromVersion: 2,
  toVersion: 3,
  supported: true,
  truncated: false,
  addedLines: 2,
  removedLines: 1,
  hunks: [
    {
      fromStart: 1,
      fromCount: 2,
      toStart: 1,
      toCount: 3,
      lines: [
        { kind: 'equal', fromLine: 1, toLine: 1, text: '제1조 목적' },
        { kind: 'removed', fromLine: 2, toLine: null, text: '초판 내용' },
        { kind: 'added', fromLine: null, toLine: 2, text: '개정된 내용' },
        { kind: 'added', fromLine: null, toLine: 3, text: '추가 조항' },
      ],
    },
  ],
};

function stubSource(more: Partial<VersionsSource> = {}): VersionsSource {
  return {
    canWrite: true,
    list: () => Promise.resolve(SAMPLE_VERSIONS),
    bytes: () => Promise.resolve(new Blob(['x'])),
    diff: () => Promise.resolve(SAMPLE_DIFF),
    upload: () => Promise.resolve(undefined),
    add: () => Promise.reject(new Error('unused')),
    restore: () => Promise.reject(new Error('unused')),
    attachApart: () => Promise.resolve(),
    refusalOf: (): WriteRefusal => 'failed',
    userName: () => 'Ada',
    learnUsers: () => Promise.resolve(),
    me: 'u1',
    lease: () => Promise.resolve({ editing: false, editorId: '' }),
    holdLease: () => Promise.resolve({ leaseId: 'lease', seconds: 90 }),
    releaseLease: () => Promise.resolve(),
    ...more,
  };
}

afterEach(cleanup);

describe('file version diff trigger in FileVersions', () => {
  it('shows compare buttons for .hwp/.hwpx/.docx/.doc and hides them for binaries', async () => {
    for (const ext of ['.hwp', '.hwpx', '.docx', '.doc']) {
      const source = stubSource();
      const list = new VersionsList(source);
      render(FileVersions, {
        list,
        source,
        shown: 3,
        accept: ext,
        fileName: `contract${ext}`,
        onView: vi.fn(),
        onDownload: vi.fn(),
        onWritten: vi.fn(),
        onClose: vi.fn(),
      });
      await vi.waitFor(() => {
        expect(screen.getAllByTestId('file-version-compare')).toHaveLength(3);
      });
      cleanup();
    }

    for (const ext of ['.png', '.pdf', '.txt']) {
      const source = stubSource();
      const list = new VersionsList(source);
      render(FileVersions, {
        list,
        source,
        shown: 3,
        accept: ext,
        fileName: `asset${ext}`,
        onView: vi.fn(),
        onDownload: vi.fn(),
        onWritten: vi.fn(),
        onClose: vi.fn(),
      });
      await vi.waitFor(() => {
        expect(screen.getByTestId('file-versions-list')).toBeTruthy();
      });
      expect(screen.queryAllByTestId('file-version-compare')).toHaveLength(0);
      cleanup();
    }
  });

  it('opens the lazy-loaded diff dialog when clicking compare on a version row', async () => {
    const diff = vi.fn(() => Promise.resolve(SAMPLE_DIFF));
    const source = stubSource({ diff });
    const list = new VersionsList(source);
    render(FileVersions, {
      list,
      source,
      shown: 3,
      accept: '.hwpx',
      fileName: '규정.hwpx',
      onView: vi.fn(),
      onDownload: vi.fn(),
      onWritten: vi.fn(),
      onClose: vi.fn(),
    });
    const buttons = await screen.findAllByTestId('file-version-compare');
    buttons[0]?.click();

    const dialog = await screen.findByTestId('file-version-diff-dialog');
    expect(dialog).toBeTruthy();
    await vi.waitFor(() => {
      expect(within(dialog).getAllByTestId('file-version-diff-line')).toHaveLength(4);
    });
    expect(diff).toHaveBeenCalledWith(2, 3, expect.any(AbortSignal));
  });
});

describe('FileVersionDiffDialog', () => {
  it('renders added, removed, and context lines with accessible labels and swap controls', async () => {
    const loadDiff = vi.fn((from: number, to: number) =>
      Promise.resolve({
        ...SAMPLE_DIFF,
        fromVersion: from,
        toVersion: to,
      }),
    );

    render(FileVersionDiffDialog, {
      open: true,
      versions: SAMPLE_VERSIONS,
      fileName: '규정.docx',
      fromVersion: 2,
      toVersion: 3,
      loadDiff,
    });

    const lines = await screen.findAllByTestId('file-version-diff-line');
    expect(lines).toHaveLength(4);
    expect(lines[0]?.dataset.diffKind).toBe('equal');
    expect(lines[1]?.dataset.diffKind).toBe('removed');
    expect(lines[1]?.textContent).toContain('-');
    expect(lines[1]?.textContent).toContain('Removed line');
    expect(lines[1]?.textContent).toContain('초판 내용');
    expect(lines[2]?.dataset.diffKind).toBe('added');
    expect(lines[2]?.textContent).toContain('+');
    expect(lines[2]?.textContent).toContain('Added line');
    expect(lines[2]?.textContent).toContain('개정된 내용');

    screen.getByTestId('file-version-diff-swap').click();
    await vi.waitFor(() => {
      expect(loadDiff).toHaveBeenLastCalledWith(3, 2, expect.any(AbortSignal));
    });
  });

  it('aborts in-flight requests and ignores stale responses when switching versions', async () => {
    const signals: AbortSignal[] = [];
    const resolvers: ((value: FileVersionDiff) => void)[] = [];
    const loadDiff = vi.fn(
      (_from: number, _to: number, signal?: AbortSignal) =>
        new Promise<FileVersionDiff>((resolve) => {
          if (signal) signals.push(signal);
          resolvers.push(resolve);
        }),
    );

    render(FileVersionDiffDialog, {
      open: true,
      versions: SAMPLE_VERSIONS,
      fileName: '규정.hwp',
      fromVersion: 1,
      toVersion: 2,
      loadDiff,
    });

    await vi.waitFor(() => {
      expect(loadDiff).toHaveBeenCalledTimes(1);
    });

    const toSelect = screen.getByTestId<HTMLSelectElement>('file-version-diff-to');
    await fireEvent.change(toSelect, { target: { value: '3' } });

    await vi.waitFor(() => {
      expect(loadDiff).toHaveBeenCalledTimes(2);
    });
    expect(signals[0]?.aborted).toBe(true);
    expect(signals[1]?.aborted).toBe(false);

    // Resolve the second (fresh) request first, then resolve the first (stale) request late.
    resolvers[1]?.({
      fromVersion: 1,
      toVersion: 3,
      supported: true,
      truncated: false,
      addedLines: 1,
      removedLines: 0,
      hunks: [
        {
          fromStart: 1,
          fromCount: 0,
          toStart: 1,
          toCount: 1,
          lines: [{ kind: 'added', fromLine: null, toLine: 1, text: '최신 응답 줄' }],
        },
      ],
    });

    await vi.waitFor(() => {
      expect(screen.getByTestId('file-version-diff-body').textContent).toContain('최신 응답 줄');
    });

    // Late resolution of the superseded first request must never overwrite the fresh diff.
    resolvers[0]?.({
      fromVersion: 1,
      toVersion: 2,
      supported: true,
      truncated: false,
      addedLines: 1,
      removedLines: 0,
      hunks: [
        {
          fromStart: 1,
          fromCount: 0,
          toStart: 1,
          toCount: 1,
          lines: [{ kind: 'added', fromLine: null, toLine: 1, text: '오래된 응답 줄' }],
        },
      ],
    });
    await Promise.resolve();
    await Promise.resolve();

    const bodyText = screen.getByTestId('file-version-diff-body').textContent;
    expect(bodyText).toContain('최신 응답 줄');
    expect(bodyText).not.toContain('오래된 응답 줄');
  });

  it('shows truncated notice, unsupported/empty states, and retries on failure', async () => {
    let attempt = 0;
    const loadDiff = vi.fn(() => {
      attempt += 1;
      if (attempt === 1) return Promise.reject(new Error('network down'));
      if (attempt === 2) {
        return Promise.resolve({
          ...SAMPLE_DIFF,
          truncated: true,
        });
      }
      return Promise.resolve({
        fromVersion: 1,
        toVersion: 1,
        supported: true,
        truncated: false,
        addedLines: 0,
        removedLines: 0,
        hunks: [],
      });
    });

    render(FileVersionDiffDialog, {
      open: true,
      versions: SAMPLE_VERSIONS,
      fileName: '대용량.docx',
      fromVersion: 1,
      toVersion: 2,
      loadDiff,
    });

    const retry = await screen.findByTestId('file-version-diff-retry');
    retry.click();

    await vi.waitFor(() => {
      expect(screen.getByTestId('file-version-diff-truncated')).toBeTruthy();
    });

    const toSelect = screen.getByTestId<HTMLSelectElement>('file-version-diff-to');
    await fireEvent.change(toSelect, { target: { value: '1' } });
    await vi.waitFor(() => {
      expect(screen.getByTestId('file-version-diff-empty')).toBeTruthy();
    });
  });

  it('distinguishes empty truncated diff from an exact identical-version diff', async () => {
    const loadDiff = vi.fn(() =>
      Promise.resolve({
        fromVersion: 1,
        toVersion: 2,
        supported: true,
        truncated: true,
        addedLines: 0,
        removedLines: 0,
        hunks: [],
      }),
    );

    render(FileVersionDiffDialog, {
      open: true,
      versions: SAMPLE_VERSIONS,
      fileName: '장문계약서.docx',
      fromVersion: 1,
      toVersion: 2,
      loadDiff,
    });

    const empty = await screen.findByTestId('file-version-diff-empty');
    expect(empty.textContent).toContain('compared portion');
    expect(empty.textContent).not.toContain('No text differences between the selected versions.');
  });

  it('aborts memory-mode ZIP decompression cleanly when an entry exceeds 8 MiB', async () => {
    const entryName = Buffer.from('word/document.xml', 'utf8');
    const hugePlain = Buffer.alloc(10 * 1024 * 1024, 0x41);
    const compressed = deflateRawSync(hugePlain);
    const header = Buffer.alloc(30);
    header.writeUInt32LE(0x04034b50, 0);
    header.writeUInt16LE(20, 4);
    header.writeUInt16LE(8, 8); // DEFLATE
    header.writeUInt32LE(compressed.length, 18);
    header.writeUInt32LE(hugePlain.length, 22);
    header.writeUInt16LE(entryName.length, 26);
    const zipBlob = new Blob([Buffer.concat([header, entryName, compressed])]);

    const extracted = await extractMemoryDocumentText(zipBlob);
    expect(extracted).toBe('');
  });

  it('reads the lines of a stored Word part, its entities decoded, and nothing of a part that is no XML', async () => {
    const stored = (name: string, text: string) => {
      const [entryName, plain] = [Buffer.from(name, 'utf8'), Buffer.from(text, 'utf8')];
      const header = Buffer.alloc(30);
      header.writeUInt32LE(0x04034b50, 0);
      header.writeUInt32LE(plain.length, 18);
      header.writeUInt32LE(plain.length, 22);
      header.writeUInt16LE(entryName.length, 26);
      return Buffer.concat([header, entryName, plain]);
    };
    const word =
      '<w:document xmlns:w="urn:w"><w:body>' +
      '<w:p><w:r><w:t>Tom &amp; Jerry &lt;3</w:t></w:r></w:p>' +
      '<w:p><w:r><w:t>one</w:t><w:br/><w:t xml:space="preserve">  two  </w:t></w:r></w:p>' +
      '</w:body></w:document>';
    const read = (bytes: Buffer<ArrayBuffer>) => extractMemoryDocumentText(new Blob([bytes]));

    expect(await read(stored('word/document.xml', word))).toBe('Tom & Jerry <3\none\ntwo');
    expect(await read(stored('word/document.xml', '<w:p>unclosed'))).toBe('');
  });
});
