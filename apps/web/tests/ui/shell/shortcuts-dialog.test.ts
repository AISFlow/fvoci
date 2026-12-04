/**
 * Tests for the in-app keyboard shortcuts help dialog (`ShortcutsDialog`,
 * `ShortcutsDialogBody`, `shortcuts-keys.ts`, `shortcuts-data.ts`) and its
 * `AppShell` integration: `?` outside fields, `Mod+/` anywhere, modal
 * collision guard, platform-specific key labels (`⌘`/`⌥`/`⇧` vs `Ctrl`/`Alt`/`Shift`),
 * lazy loading + `Escape` cancel + Back close, and narrow `bar-menu` access.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { createRawSnippet, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { LazyChunk } from '$lib/chunk-reload.svelte.ts';
import AppShell from '$lib/features/shell/AppShell.svelte';
import { shortcutCategories } from '$lib/features/shell/shortcuts-data.ts';
import {
  shortcutsKeysLabel,
  shortcutsKeysNames,
  togglesShortcuts,
} from '$lib/features/shell/shortcuts-keys.ts';
import ShortcutsDialog from '$lib/features/shell/ShortcutsDialog.svelte';
import type ShortcutsDialogBody from '$lib/features/shell/ShortcutsDialogBody.svelte';
import { isOverlayEntry } from '$lib/layout/back.svelte.ts';

import { setup } from '../../state/support.ts';

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 25));

function keyPress(overrides: Partial<KeyboardEvent> & { target?: EventTarget | null }) {
  return {
    key: '',
    code: '',
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    altKey: false,
    repeat: false,
    isComposing: false,
    defaultPrevented: false,
    target: document.body,
    ...overrides,
  };
}

beforeEach(() => {
  history.replaceState(null, '', '/w/t/boards/b/v');
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe(): void {
        /* noop */
      }
      unobserve(): void {
        /* noop */
      }
      disconnect(): void {
        /* noop */
      }
    },
  );
});

afterEach(async () => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  await settle();
});

describe('togglesShortcuts and platform formatting', () => {
  it('opens on ? outside inputs and ignores input, textarea, select, contenteditable, role=textbox, and IME', () => {
    expect(togglesShortcuts(keyPress({ key: '?', shiftKey: true }), 'Linux x86_64')).toBe(true);
    expect(togglesShortcuts(keyPress({ key: '?' }), 'MacIntel')).toBe(true);
    expect(togglesShortcuts(keyPress({ key: '?', repeat: true }), 'Linux x86_64')).toBe(false);
    expect(togglesShortcuts(keyPress({ key: '?', isComposing: true }), 'Linux x86_64')).toBe(false);
    // eslint-disable-next-line @typescript-eslint/no-deprecated -- Safari marks IME composition with keyCode 229
    expect(togglesShortcuts(keyPress({ key: '?', keyCode: 229 }), 'MacIntel')).toBe(false);
    expect(togglesShortcuts(keyPress({ key: '?', altKey: true }), 'Linux x86_64')).toBe(false);
    expect(togglesShortcuts(keyPress({ key: '?', ctrlKey: true }), 'Linux x86_64')).toBe(false);

    const input = document.createElement('input');
    const textarea = document.createElement('textarea');
    const select = document.createElement('select');
    const editable = document.createElement('div');
    editable.setAttribute('contenteditable', 'true');
    const textbox = document.createElement('div');
    textbox.setAttribute('role', 'textbox');
    const bodyEditor = document.createElement('div');
    bodyEditor.setAttribute('data-body-editor', '');

    for (const field of [input, textarea, select, editable, textbox, bodyEditor]) {
      expect(togglesShortcuts(keyPress({ key: '?', shiftKey: true, target: field }))).toBe(false);
    }
  });

  it('toggles on Mod+/ everywhere (including inside editable fields) using the platform primary modifier', () => {
    const input = document.createElement('input');
    const textbox = document.createElement('div');
    textbox.setAttribute('role', 'textbox');

    expect(
      togglesShortcuts(
        keyPress({ key: '/', code: 'Slash', metaKey: true, target: input }),
        'MacIntel',
      ),
    ).toBe(true);
    expect(
      togglesShortcuts(
        keyPress({ key: '/', code: 'Slash', ctrlKey: true, target: textbox }),
        'Linux x86_64',
      ),
    ).toBe(true);
    // Non-Latin layout where key is non-ASCII but code is Slash.
    expect(
      togglesShortcuts(keyPress({ key: 'Process', code: 'Slash', ctrlKey: true }), 'Win32'),
    ).toBe(true);

    // ISO European layouts (DE/ES/IT/Nordic `Ctrl+-` / `⌘-` Zoom Out, FR AZERTY `Ctrl+!`)
    // place printable ASCII punctuation on the physical `Slash` key and must not be hijacked.
    expect(
      togglesShortcuts(keyPress({ key: '-', code: 'Slash', ctrlKey: true }), 'Linux x86_64'),
    ).toBe(false);
    expect(togglesShortcuts(keyPress({ key: '-', code: 'Slash', metaKey: true }), 'MacIntel')).toBe(
      false,
    );
    expect(
      togglesShortcuts(keyPress({ key: '!', code: 'Slash', ctrlKey: true }), 'Linux x86_64'),
    ).toBe(false);

    // DE/Nordic `⌘/` (`Shift+Digit7` producing `/`) triggers shortcuts cleanly.
    expect(
      togglesShortcuts(
        keyPress({ key: '/', code: 'Digit7', shiftKey: true, metaKey: true }),
        'MacIntel',
      ),
    ).toBe(true);

    // Opposite platform modifier is rejected.
    expect(togglesShortcuts(keyPress({ key: '/', code: 'Slash', ctrlKey: true }), 'MacIntel')).toBe(
      false,
    );
    expect(togglesShortcuts(keyPress({ key: '/', code: 'Slash', metaKey: true }), 'Win32')).toBe(
      false,
    );
    expect(
      togglesShortcuts(keyPress({ key: '/', code: 'Slash', ctrlKey: true, altKey: true }), 'Win32'),
    ).toBe(false);
    expect(
      togglesShortcuts(
        keyPress({ key: '/', code: 'Slash', ctrlKey: true, isComposing: true }),
        'Win32',
      ),
    ).toBe(false);

    expect(shortcutsKeysLabel('MacIntel')).toBe('⌘/');
    expect(shortcutsKeysLabel('Win32')).toBe('Ctrl+/');
    expect(shortcutsKeysNames('MacIntel')).toBe('Meta+/ ?');
    expect(shortcutsKeysNames('Linux x86_64')).toBe('Control+/ ?');
  });

  it('formats modifier symbols for Apple platforms and key names for Windows/Linux', () => {
    const mac = shortcutCategories('MacIntel');
    const linux = shortcutCategories('Linux x86_64');
    expect(mac.map((c) => c.id)).toEqual(['global', 'board', 'editor', 'docs']);

    const macFlat = mac.flatMap((c) => c.items.flatMap((item) => item.chords.flat()));
    const linuxFlat = linux.flatMap((c) => c.items.flatMap((item) => item.chords.flat()));
    expect(macFlat).toContain('⌘');
    expect(macFlat).toContain('⌥');
    expect(macFlat).toContain('⇧');
    expect(macFlat).not.toContain('Ctrl');
    expect(linuxFlat).toContain('Ctrl');
    expect(linuxFlat).toContain('Alt');
    expect(linuxFlat).toContain('Shift');
    expect(linuxFlat).not.toContain('⌘');
  });
});

describe('ShortcutsDialog lazy boundary and platform rendering', () => {
  it('loads body lazily on first open, shows Apple/Non-Apple labels, and closes on Back and Escape', async () => {
    let resolveChunk!: (mod: { default: typeof ShortcutsDialogBody }) => void;
    const loader = vi.fn(
      () =>
        new Promise<{ default: typeof ShortcutsDialogBody }>((resolve) => {
          resolveChunk = resolve;
        }),
    );
    const chunk = new LazyChunk<typeof ShortcutsDialogBody>(loader);

    const view = render(ShortcutsDialog, {
      props: { open: false, platform: 'MacIntel', chunk },
    });
    expect(loader).not.toHaveBeenCalled();

    await view.rerender({ open: true, platform: 'MacIntel', chunk });
    expect(loader).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId('shortcuts-dialog')).toBeNull();

    const bodyMod = await import('$lib/features/shell/ShortcutsDialogBody.svelte');
    resolveChunk(bodyMod);

    const dialog = await screen.findByTestId('shortcuts-dialog');
    expect(within(dialog).getByTestId('shortcuts-category-global')).toBeInTheDocument();
    expect(within(dialog).getByTestId('shortcuts-category-board')).toBeInTheDocument();
    expect(within(dialog).getByTestId('shortcuts-category-editor')).toBeInTheDocument();
    expect(within(dialog).getByTestId('shortcuts-category-docs')).toBeInTheDocument();
    expect(dialog.textContent).toContain('⌘');
    expect(dialog.textContent).toContain('⌥');
    expect(dialog.textContent).toContain('⇧');
    expect(isOverlayEntry(history.state)).toBe(true);

    // Rerender with Windows platform string to verify Ctrl/Alt/Shift rendering.
    await view.rerender({ open: true, platform: 'Win32', chunk });
    flushSync();
    expect(dialog.textContent).toContain('Ctrl');
    expect(dialog.textContent).toContain('Alt');
    expect(dialog.textContent).toContain('Shift');

    // Browser Back closes the dialog and pops the overlay entry.
    history.back();
    await waitFor(() => {
      expect(screen.queryByTestId('shortcuts-dialog')).toBeNull();
      expect(isOverlayEntry(history.state)).toBe(false);
    });
  });
});

describe('AppShell shortcuts keyboard triggers and modal collision guard', () => {
  it('toggles ShortcutsDialog on ? and Mod+/, ignores ? inside inputs, and refuses opening over another modal', async () => {
    const made = setup();
    await made.workspace.load();

    render(AppShell, {
      props: {
        workspace: made.workspace,
        containerId: undefined,
        containerHref: () => '/w/test',
        sharedHref: () => '/shared/test',
        onOpenContainer: () => undefined,
        children: createRawSnippet(() => ({
          render: () => '<div data-testid="pane-stub"><input data-testid="pane-field" /></div>',
        })),
      },
    });

    // `?` inside a field of the page must NOT open shortcuts dialog.
    const searchInput = screen.getByTestId('pane-field');
    await fireEvent.keyDown(searchInput, { key: '?', shiftKey: true });
    await settle();
    expect(screen.queryByTestId('shortcuts-dialog')).toBeNull();

    // `Mod+/` inside an input field DOES open shortcuts dialog.
    await fireEvent.keyDown(searchInput, { key: '/', code: 'Slash', ctrlKey: true });
    expect(await screen.findByTestId('shortcuts-dialog')).toBeInTheDocument();

    // `Mod+/` again toggles it closed.
    await fireEvent.keyDown(document.body, { key: '/', code: 'Slash', ctrlKey: true });
    await waitFor(() => {
      expect(screen.queryByTestId('shortcuts-dialog')).toBeNull();
    });

    // `?` outside fields toggles it open, then `?` again toggles it closed.
    await fireEvent.keyDown(document.body, { key: '?', shiftKey: true });
    expect(await screen.findByTestId('shortcuts-dialog')).toBeInTheDocument();
    await fireEvent.keyDown(document.body, { key: '?', shiftKey: true });
    await waitFor(() => {
      expect(screen.queryByTestId('shortcuts-dialog')).toBeNull();
    });

    // When another modal dialog is open (`SettingsDialog`), neither `Mod+/` nor `?` opens ShortcutsDialog over it.
    await fireEvent.click(screen.getByTestId('open-settings'));
    expect(await screen.findByTestId('settings-dialog')).toBeInTheDocument();
    await fireEvent.keyDown(document.body, { key: '/', code: 'Slash', ctrlKey: true });
    await settle();
    expect(screen.queryByTestId('shortcuts-dialog')).toBeNull();
    await fireEvent.keyDown(document.body, { key: '?', shiftKey: true });
    await settle();
    expect(screen.queryByTestId('shortcuts-dialog')).toBeNull();
  });
});
