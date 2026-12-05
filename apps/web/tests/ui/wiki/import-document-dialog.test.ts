/**
 * UI lifecycle regression tests for `ImportDocumentDialog`:
 * - external dismissal mid-flight (browser Back via `provideLazyCloseOnBack` or wiki switch)
 *   suppresses late `onImported` navigation;
 * - reopening and submitting a second upload while the first slow upload is still pending
 *   keeps `submitting` active when the stale first request settles;
 * - a `400` refusal at `/parentId` resets the stale parent selection and shows a clear alert.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import ImportDocumentDialog from '$lib/features/wiki/ImportDocumentDialog.svelte';
import { BackendError } from '$lib/state/backend.ts';
import type { WikiPageDetail } from '$lib/state/wiki-types.ts';
import { WikiStore } from '$lib/state/wiki.svelte.ts';

import { setup } from '../../state/support.ts';

afterEach(() => {
  cleanup();
});

function deferred<T>(): {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (error: unknown) => void;
} {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function fakePage(wikiId: string, id: string, title: string): WikiPageDetail {
  return {
    id,
    wikiId,
    parentId: '',
    title,
    icon: '',
    order: 'V',
    body: {
      type: 'doc',
      content: [{ type: 'paragraph', content: [{ type: 'text', text: title }] }],
    },
    createdBy: 'u1',
    modifiedBy: 'u1',
    createdAt: 1,
    updatedAt: 1,
  };
}

async function openWikiStore() {
  const made = setup();
  await made.workspace.load();
  const wiki = await made.backend.wiki.createWiki(made.world.workspace.id, {
    title: 'Docs',
    visibility: 'private',
  });
  const store = new WikiStore(made.workspace, wiki.id);
  await store.load();
  return { ...made, wikiId: wiki.id, store };
}

async function chooseFile(file: File): Promise<void> {
  const input = await screen.findByTestId<HTMLInputElement>('import-document-file');
  Object.defineProperty(input, 'files', { value: [file], configurable: true });
  await fireEvent.change(input);
}

describe('ImportDocumentDialog lifecycle and refusal handling', () => {
  it('suppresses late onImported navigation when dismissed mid-flight and protects a newer upload', async () => {
    const made = await openWikiStore();
    try {
      const first = deferred<WikiPageDetail>();
      const second = deferred<WikiPageDetail>();
      const importSpy = vi
        .spyOn(made.store, 'importDocumentPage')
        .mockImplementationOnce(() => first.promise)
        .mockImplementationOnce(() => second.promise);
      const onImported = vi.fn();

      const view = render(ImportDocumentDialog, {
        props: { open: true, wiki: made.store, onImported },
      });

      await chooseFile(new File(['# Slow'], 'slow.docx'));
      const submitBtn = screen.getByTestId<HTMLButtonElement>('import-document-submit');
      await fireEvent.click(submitBtn);
      await waitFor(() => {
        expect(importSpy).toHaveBeenCalledTimes(1);
        expect(submitBtn.disabled).toBe(true);
      });

      // Simulate browser Back (`provideLazyCloseOnBack`) or wiki switch closing `open` externally.
      await view.rerender({ open: false, wiki: made.store, onImported });
      await tick();

      // Reopen and kick off a second upload while the first request is still pending.
      await view.rerender({ open: true, wiki: made.store, onImported });
      await chooseFile(new File(['# Fresh'], 'fresh.hwpx'));
      const secondSubmit = screen.getByTestId<HTMLButtonElement>('import-document-submit');
      await fireEvent.click(secondSubmit);
      await waitFor(() => {
        expect(importSpy).toHaveBeenCalledTimes(2);
        expect(secondSubmit.disabled).toBe(true);
      });

      // Stale first upload resolves: must NOT call onImported and must NOT reset submitting for #2.
      first.resolve(fakePage(made.wikiId, 'page-stale', 'Stale'));
      await tick();
      await Promise.resolve();
      expect(onImported).not.toHaveBeenCalled();
      expect(secondSubmit.disabled).toBe(true);

      // Active second upload resolves: navigates to page-fresh.
      const freshPage = fakePage(made.wikiId, 'page-fresh', 'Fresh');
      second.resolve(freshPage);
      await waitFor(() => {
        expect(onImported).toHaveBeenCalledTimes(1);
      });
      expect(onImported).toHaveBeenCalledWith(freshPage);
    } finally {
      made.store.close();
    }
  });

  it('suppresses late onImported when dialog stays closed after dismissal', async () => {
    const made = await openWikiStore();
    try {
      const pending = deferred<WikiPageDetail>();
      vi.spyOn(made.store, 'importDocumentPage').mockImplementationOnce(() => pending.promise);
      const onImported = vi.fn();

      const view = render(ImportDocumentDialog, {
        props: { open: true, wiki: made.store, onImported },
      });

      await chooseFile(new File(['# Late'], 'late.hwp'));
      await fireEvent.click(screen.getByTestId('import-document-submit'));
      await view.rerender({ open: false, wiki: made.store, onImported });
      await tick();

      pending.resolve(fakePage(made.wikiId, 'page-late', 'Late'));
      await tick();
      await Promise.resolve();
      expect(onImported).not.toHaveBeenCalled();
    } finally {
      made.store.close();
    }
  });

  it('resets stale parentId and displays a specific alert on 400 refusal at /parentId', async () => {
    const made = await openWikiStore();
    try {
      const parent = await made.store.createPage({ title: 'Parent Page' });
      if (!parent) throw new Error('expected parent page');
      const parentId = parent.id;
      vi.spyOn(made.store, 'importDocumentPage').mockRejectedValueOnce(
        new BackendError(400, {
          detail: 'parent not found',
          errors: [{ pointer: '/parentId', detail: 'parent not found', reason: 'not_found' }],
        }),
      );
      const onImported = vi.fn();

      render(ImportDocumentDialog, {
        props: { open: true, wiki: made.store, initialParentId: parentId, onImported },
      });

      const select = await screen.findByTestId<HTMLSelectElement>('import-document-parent');
      expect(select.value).toBe(parentId);

      await chooseFile(new File(['# Child'], 'child.docx'));
      await fireEvent.click(screen.getByTestId('import-document-submit'));

      const alert = await screen.findByTestId('import-document-error');
      expect(alert).toHaveTextContent(/parent page is no longer available/i);
      expect(select.value).toBe('');
      expect(onImported).not.toHaveBeenCalled();
    } finally {
      made.store.close();
    }
  });

  it('normalizes NFD filename and title to NFC before submitting importDocumentPage', async () => {
    const made = await openWikiStore();
    try {
      const importSpy = vi
        .spyOn(made.store, 'importDocumentPage')
        .mockResolvedValueOnce(fakePage(made.wikiId, 'page-nfc', '회의록'));
      const onImported = vi.fn();

      render(ImportDocumentDialog, {
        props: { open: true, wiki: made.store, onImported },
      });

      const nfdFile = new File(['# 내용'], '\u1112\u116C\u110B\u1174\u1105\u1169\u11A8.hwpx');
      await chooseFile(nfdFile);
      const titleInput = screen.getByTestId<HTMLInputElement>('import-document-title');
      await fireEvent.input(titleInput, {
        target: { value: '\u110E\u1169\u110B\u1161\u11AB' },
      });
      await fireEvent.click(screen.getByTestId('import-document-submit'));

      await waitFor(() => {
        expect(importSpy).toHaveBeenCalledTimes(1);
      });
      const [passedFile, passedOptions] = importSpy.mock.calls[0] ?? [];
      expect(passedFile?.name).toBe('회의록.hwpx');
      expect(passedOptions?.title).toBe('초안');
    } finally {
      made.store.close();
    }
  });
});
