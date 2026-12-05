/**
 * Unit tests for document-to-wiki-page import:
 * filename title derivation, structured memory parsing, `WikiStore.importDocumentPage`,
 * permission/depth guards, and `ServerWikis.importDocumentPage` multipart wire contract.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { pageRows } from '$lib/logic/page-tree.ts';
import { deriveImportedTitle, parseMemoryDocument } from '$lib/state/memory/wiki-doc-import.ts';
import { BackendError, isBackendError } from '$lib/state/backend.ts';
import { WikiStore } from '$lib/state/wiki.svelte.ts';
import { Workspace } from '$lib/state/workspace.svelte.ts';

import { serverBackend, setup } from './support.ts';

afterEach(() => {
  vi.unstubAllGlobals();
});

async function openWiki(visibility: 'open' | 'private' = 'private') {
  const made = setup();
  await made.workspace.load();
  const wiki = await made.backend.wiki.createWiki(made.world.workspace.id, {
    title: 'Handbook',
    visibility,
  });
  const store = new WikiStore(made.workspace, wiki.id);
  await store.load();
  return { ...made, wikiId: wiki.id, store };
}

describe('deriveImportedTitle', () => {
  it('prefers an explicit trimmed title over the filename stem', () => {
    expect(deriveImportedTitle('  Q4 Plan  ', 'ignored.docx')).toBe('Q4 Plan');
  });

  it('strips supported extensions case-insensitively and removes path prefixes', () => {
    expect(deriveImportedTitle(undefined, '회의록.hwpx')).toBe('회의록');
    expect(deriveImportedTitle('', 'C:\\docs\\Spec.DOCX')).toBe('Spec');
    expect(deriveImportedTitle('   ', '/tmp/report.hwp')).toBe('report');
    expect(deriveImportedTitle(undefined, '\u1112\u116C\u110B\u1174\u1105\u1169\u11A8.hwpx')).toBe(
      '회의록',
    );
    expect(deriveImportedTitle('  \u110E\u1169\u110B\u1161\u11AB  ', 'ignored.hwp')).toBe('초안');
  });
});

describe('parseMemoryDocument', () => {
  it('builds headings, paragraphs, and table nodes from structured text', async () => {
    const file = new File(['# 개요\n본문 문단입니다.\n항목 | 담당\n설계 | 민지'], 'spec.hwpx', {
      type: 'application/hwp+zip',
    });
    const body = await parseMemoryDocument(file);
    expect(body.type).toBe('doc');
    expect(body.content?.map((node) => node.type)).toEqual(['heading', 'paragraph', 'table']);
    expect(body.content?.[0]?.attrs).toEqual({ level: 1 });
    const table = body.content?.[2];
    expect(table?.content).toHaveLength(2);
    expect(table?.content?.[0]?.content?.map((cell) => cell.type)).toEqual([
      'tableHeader',
      'tableHeader',
    ]);
    expect(table?.content?.[1]?.content?.map((cell) => cell.type)).toEqual([
      'tableCell',
      'tableCell',
    ]);
  });

  it('refuses encrypted, unsupported, and corrupt documents with 422 reasons', async () => {
    await expect(
      parseMemoryDocument(new File(['ENCRYPTED:secret'], 'locked.hwp')),
    ).rejects.toMatchObject({
      status: 422,
      reason: 'document_encrypted',
    });

    await expect(parseMemoryDocument(new File(['plain text'], 'notes.txt'))).rejects.toMatchObject({
      status: 422,
      reason: 'document_unsupported',
    });

    await expect(
      parseMemoryDocument(new File(['CORRUPT:broken'], 'broken.docx')),
    ).rejects.toMatchObject({
      status: 422,
      reason: 'document_unreadable',
    });
  });
});

describe('WikiStore.importDocumentPage', () => {
  it('creates an editable page at root and under a chosen parent with structured body', async () => {
    const made = await openWiki();
    try {
      const rootFile = new File(
        ['# Quarterly Plan\nSummary paragraph.\nOwner | Status\nMinji | Ready'],
        'quarterly.docx',
      );
      const root = await made.store.importDocumentPage(rootFile);
      expect(root.title).toBe('quarterly');
      expect(root.parentId).toBe('');
      expect(root.body?.content?.map((node) => node.type)).toEqual([
        'heading',
        'paragraph',
        'table',
      ]);
      expect(pageRows(made.store.tree, () => true).map((row) => row.page.id)).toContain(root.id);

      const childFile = new File(['## Follow-up\nDetails here.'], 'notes.hwpx');
      const child = await made.store.importDocumentPage(childFile, {
        title: 'Custom Child Title',
        parentId: root.id,
      });
      expect(child.title).toBe('Custom Child Title');
      expect(child.parentId).toBe(root.id);
      const childRow = pageRows(made.store.tree, () => true).find(
        (row) => row.page.id === child.id,
      );
      expect(childRow?.page.parentId).toBe(root.id);
    } finally {
      made.store.close();
    }
  });

  it('refuses viewers with 403 and preserves tree state on 422 failures', async () => {
    const made = await openWiki('private');
    await made.backend.addMember(made.wikiId, made.other.userId, 'viewer');
    const viewerWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await viewerWorkspace.load();
    const viewerStore = new WikiStore(viewerWorkspace, made.wikiId);
    await viewerStore.load();

    try {
      await expect(
        viewerStore.importDocumentPage(new File(['# Blocked'], 'blocked.docx')),
      ).rejects.toMatchObject({ status: 403 });

      await expect(
        made.store.importDocumentPage(new File(['ENCRYPTED:1'], 'secret.hwp')),
      ).rejects.toMatchObject({ status: 422, reason: 'document_encrypted' });
      expect(made.store.tree).toHaveLength(0);
    } finally {
      viewerStore.close();
      viewerWorkspace.close();
      made.store.close();
    }
  });
});

describe('ServerWikis.importDocumentPage', () => {
  it('posts multipart FormData and maps RFC 9457 422 responses to BackendError', async () => {
    const calls: { method: string; url: string; fields: Record<string, string | File> }[] = [];
    vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
      const fields: Record<string, string | File> = {};
      if (init.body instanceof FormData) {
        for (const [key, value] of init.body.entries()) fields[key] = value;
      }
      calls.push({ method: init.method ?? 'GET', url, fields });
      if (calls.length === 1) {
        return new Response(
          JSON.stringify({
            id: 'p1',
            wikiId: 'wiki1',
            parentId: 'parent1',
            title: 'Imported spec',
            icon: '',
            order: 'V',
            body: {
              type: 'doc',
              content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Hello' }] }],
            },
            createdBy: 'u1',
            createdAt: 1,
            updatedAt: 2,
          }),
          { status: 201, headers: { 'Content-Type': 'application/json' } },
        );
      }
      return new Response(
        JSON.stringify({
          type: '/problems/unprocessable-entity',
          title: 'Unprocessable entity',
          status: 422,
          detail: 'encrypted document',
          reason: 'document_encrypted',
        }),
        { status: 422, headers: { 'Content-Type': 'application/problem+json' } },
      );
    });

    const backend = serverBackend('/base');
    const docFile = new File(['abc'], 'spec.docx', {
      type: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    });
    const created = await backend.wiki.importDocumentPage('wiki1', docFile, {
      title: 'Imported spec',
      parentId: 'parent1',
    });

    expect(created.id).toBe('p1');
    expect(created.parentId).toBe('parent1');
    expect(calls[0]?.method).toBe('POST');
    expect(calls[0]?.url).toBe('/base/api/v1/w/w1/wikis/wiki1/pages/import');
    expect(calls[0]?.fields.title).toBe('Imported spec');
    expect(calls[0]?.fields.parentId).toBe('parent1');
    expect(calls[0]?.fields.file).toBeInstanceOf(File);

    try {
      await backend.wiki.importDocumentPage('wiki1', new File(['x'], 'locked.hwp'));
      expect.unreachable('expected 422 BackendError');
    } catch (error) {
      expect(error).toBeInstanceOf(BackendError);
      expect(isBackendError(error)).toBe(true);
      if (isBackendError(error)) {
        expect(error.status).toBe(422);
        expect(error.reason).toBe('document_encrypted');
      }
    }
  });

  it('normalizes macOS NFD filename and title to NFC in multipart FormData', async () => {
    const fields: Record<string, string | File> = {};
    vi.stubGlobal('fetch', async (_url: string, init: RequestInit) => {
      if (init.body instanceof FormData) {
        for (const [key, value] of init.body.entries()) fields[key] = value;
      }
      return new Response(
        JSON.stringify({
          id: 'p2',
          wikiId: 'wiki1',
          parentId: '',
          title: '초안',
          icon: '',
          order: 'V',
          body: null,
          createdBy: 'u1',
          createdAt: 1,
          updatedAt: 2,
        }),
        { status: 201, headers: { 'Content-Type': 'application/json' } },
      );
    });

    const backend = serverBackend('/base');
    const nfdFile = new File(['abc'], '\u1112\u116C\u110B\u1174\u1105\u1169\u11A8.hwpx');
    await backend.wiki.importDocumentPage('wiki1', nfdFile, {
      title: '\u110E\u1169\u110B\u1161\u11AB',
    });

    expect(fields.title).toBe('초안');
    expect(fields.file).toBeInstanceOf(File);
    expect((fields.file as File).name).toBe('회의록.hwpx');
  });
});
