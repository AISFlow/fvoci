/**
 * Back-button handling of the Hangul document editor overlay (`FileEditor.svelte`):
 * pressing Back closes the editor cleanly when there are no unsaved changes,
 * asks before discarding when dirty (re-arming the guard so repeated Back presses
 * never navigate away from the page), and stays put while a save is busy.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import FileEditor from '$lib/components/file-viewer/FileEditor.svelte';
import type { EditedFile } from '$lib/file-viewer/editing.svelte.ts';
import type { FromEditor } from '$lib/file-viewer/editor-protocol.ts';
import type { VersionsSource } from '$lib/file-viewer/versions.svelte.ts';
import { m } from '$lib/i18n/paraglide/messages.js';
import { isOverlayEntry } from '$lib/layout/back.svelte.ts';

import { koreanHwpx } from '../support/hwp-files.ts';

vi.mock('$lib/file-viewer/engine.ts', () => ({
  ENGINE_FETCH_LIMIT: 120_000,
  engineBytes: () => Promise.resolve(new ArrayBuffer(8)),
}));

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 25));

function stubFile(): EditedFile {
  const bytes = koreanHwpx();
  const copy = new ArrayBuffer(bytes.byteLength);
  new Uint8Array(copy).set(bytes);
  return { name: '안건.hwpx', format: 'hwpx', bytes: copy, version: 1 };
}

function stubVersions(): VersionsSource {
  return {
    canWrite: true,
    list: () => Promise.resolve([]),
    bytes: () => Promise.resolve(new Blob()),
    upload: () => Promise.resolve(undefined),
    add: () => Promise.reject(new Error('unused')),
    restore: () => Promise.reject(new Error('unused')),
    attachApart: () => Promise.resolve(),
    refusalOf: () => 'failed',
    userName: () => undefined,
    learnUsers: () => Promise.resolve(),
    me: 'me',
    lease: () => Promise.resolve({ editing: false, editorId: '' }),
    holdLease: () => Promise.resolve({ leaseId: 'lease', seconds: 90 }),
    releaseLease: () => Promise.resolve(),
  };
}

/** Pretends the embedded editor frame posted `message` to the host window. */
function sendFromFrame(frame: HTMLIFrameElement, message: FromEditor): void {
  const fakeWindow = frame.contentWindow;
  if (!fakeWindow) throw new Error('iframe has no contentWindow');
  window.dispatchEvent(new MessageEvent('message', { data: message, source: fakeWindow }));
}

beforeEach(() => {
  history.replaceState(null, '', '/w/t/boards/b1/v1/c1');
});

afterEach(async () => {
  cleanup();
  await settle();
});

describe('FileEditor closeOnBack', () => {
  it('closes cleanly on Back without leaving the current route when there are no unsaved changes', async () => {
    const onClose = vi.fn();
    render(FileEditor, {
      file: stubFile(),
      versions: stubVersions(),
      onClose,
    });
    flushSync();

    expect(isOverlayEntry(history.state)).toBe(true);
    expect(screen.getByTestId('file-editor')).toBeInTheDocument();

    history.back();
    await settle();

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(location.pathname).toBe('/w/t/boards/b1/v1/c1');
    expect(isOverlayEntry(history.state)).toBe(false);
  });

  it('asks before discarding on Back when dirty, re-arms after Cancel or a second Back, and closes on Discard', async () => {
    const onClose = vi.fn();
    render(FileEditor, {
      file: stubFile(),
      versions: stubVersions(),
      onClose,
    });
    flushSync();

    const frame = screen.getByTestId<HTMLIFrameElement>('file-editor-frame');
    const frameWindow = frame.contentWindow;
    if (!frameWindow) throw new Error('iframe has no contentWindow');
    const postMessage = vi.spyOn(frameWindow, 'postMessage').mockImplementation(() => undefined);
    sendFromFrame(frame, { kind: 'ready' });
    await waitFor(() => {
      expect(postMessage).toHaveBeenCalled();
    });
    sendFromFrame(frame, { kind: 'opened', pages: 1 });
    sendFromFrame(frame, { kind: 'changed', dirty: true });
    await waitFor(() => {
      expect(screen.getByTestId('file-editor')).toHaveAttribute('data-dirty', 'true');
    });

    // 1st Back while dirty: opens the discard confirmation dialog and keeps the route + overlay guard.
    history.back();
    await settle();
    expect(onClose).not.toHaveBeenCalled();
    expect(location.pathname).toBe('/w/t/boards/b1/v1/c1');
    expect(await screen.findByTestId('confirm-dialog')).toBeInTheDocument();
    expect(isOverlayEntry(history.state)).toBe(true);

    // 2nd Back while confirmation dialog is open: dismisses the dialog and keeps the editor guarded.
    history.back();
    await settle();
    await waitFor(() => {
      expect(screen.queryByTestId('confirm-dialog')).toBeNull();
    });
    expect(onClose).not.toHaveBeenCalled();
    expect(location.pathname).toBe('/w/t/boards/b1/v1/c1');
    expect(isOverlayEntry(history.state)).toBe(true);

    // 3rd Back while still dirty: opens confirmation dialog again; clicking Cancel keeps editor open.
    history.back();
    await settle();
    expect(await screen.findByTestId('confirm-dialog')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: m.shared_cancel() }));
    await waitFor(() => {
      expect(screen.queryByTestId('confirm-dialog')).toBeNull();
    });
    expect(onClose).not.toHaveBeenCalled();
    expect(isOverlayEntry(history.state)).toBe(true);

    // 4th Back + Discard confirms closing.
    history.back();
    await settle();
    expect(await screen.findByTestId('confirm-dialog')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: m.file_editor_discard_confirm() }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(location.pathname).toBe('/w/t/boards/b1/v1/c1');
  });

  it('stays open and re-arms the Back guard while a save is busy', async () => {
    const onClose = vi.fn();
    render(FileEditor, {
      file: stubFile(),
      versions: stubVersions(),
      onClose,
    });
    flushSync();

    const frame = screen.getByTestId<HTMLIFrameElement>('file-editor-frame');
    const frameWindow = frame.contentWindow;
    if (!frameWindow) throw new Error('iframe has no contentWindow');
    const postMessage = vi.spyOn(frameWindow, 'postMessage').mockImplementation(() => undefined);
    sendFromFrame(frame, { kind: 'ready' });
    await waitFor(() => {
      expect(postMessage).toHaveBeenCalled();
    });
    sendFromFrame(frame, { kind: 'opened', pages: 1 });
    await waitFor(() => {
      expect(screen.getByTestId('file-editor')).toHaveAttribute('data-status', 'ready');
    });

    // Begin saving (`saving.name === 'exporting'`, so `session.busy === true`).
    await fireEvent.click(screen.getByTestId('file-editor-save'));
    await waitFor(() => {
      expect(screen.getByTestId('file-editor')).toHaveAttribute('data-saving', 'exporting');
    });

    history.back();
    await settle();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.queryByTestId('confirm-dialog')).toBeNull();
    expect(location.pathname).toBe('/w/t/boards/b1/v1/c1');
    expect(isOverlayEntry(history.state)).toBe(true);
  });

  it('dismisses SaveChoice on Back without closing the editor and re-arms the Back guard', async () => {
    const onClose = vi.fn();
    render(FileEditor, {
      file: stubFile(),
      versions: stubVersions(),
      onClose,
    });
    flushSync();

    const frame = screen.getByTestId<HTMLIFrameElement>('file-editor-frame');
    const frameWindow = frame.contentWindow;
    if (!frameWindow) throw new Error('iframe has no contentWindow');
    const postMessage = vi.spyOn(frameWindow, 'postMessage').mockImplementation(() => undefined);
    sendFromFrame(frame, { kind: 'ready' });
    await waitFor(() => {
      expect(postMessage).toHaveBeenCalled();
    });
    sendFromFrame(frame, { kind: 'opened', pages: 1 });
    await waitFor(() => {
      expect(screen.getByTestId('file-editor')).toHaveAttribute('data-status', 'ready');
    });

    await fireEvent.click(screen.getByTestId('file-editor-save'));
    await waitFor(() => {
      expect(screen.getByTestId('file-editor')).toHaveAttribute('data-saving', 'exporting');
    });

    const exportedBytes = koreanHwpx();
    const copy = new ArrayBuffer(exportedBytes.byteLength);
    new Uint8Array(copy).set(exportedBytes);
    sendFromFrame(frame, {
      kind: 'exported',
      request: 1,
      bytes: copy,
      count: 1,
      losses: [
        {
          code: 'partOmitted',
          subject: 'packagePart',
          reason: 'unsupportedByOutputFormat',
          path: 'Contents/extra.xml',
        },
      ],
      unprotected: false,
      recounts: [],
    });
    await waitFor(() => {
      expect(screen.getByTestId('file-editor')).toHaveAttribute('data-saving', 'lossy');
      expect(screen.getByTestId('file-editor-losses')).toBeInTheDocument();
    });

    // Pressing Back dismisses the SaveChoice prompt (matching Escape) and keeps the editor open.
    history.back();
    await settle();
    await waitFor(() => {
      expect(screen.getByTestId('file-editor')).toHaveAttribute('data-saving', 'idle');
      expect(screen.queryByTestId('file-editor-losses')).toBeNull();
    });
    expect(onClose).not.toHaveBeenCalled();
    expect(location.pathname).toBe('/w/t/boards/b1/v1/c1');
    expect(isOverlayEntry(history.state)).toBe(true);

    // Subsequent Back now closes cleanly because the guard was re-armed and the editor is clean.
    history.back();
    await settle();
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(location.pathname).toBe('/w/t/boards/b1/v1/c1');
  });
});
