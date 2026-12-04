/**
 * The phone's drawer hands over to what is opened from it (the settings, the
 * search) once its entry of the history is gone (`DrawerHandoff`), and the
 * hand-over is given up by Escape, by the drawer opened again and by the shell
 * going: nothing opens late over what the reader went on to do.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { DrawerHandoff } from '$lib/features/shell/drawer-handoff.ts';
import { isOverlayEntry, stepBack } from '$lib/layout/back.svelte.ts';
import { page } from '$lib/layout/room.svelte.ts';

import { setup } from '../../state/support.ts';
import DrawerHandoffHarness from './DrawerHandoffHarness.svelte';

const root = document.documentElement;
const BOUNDARIES: Record<string, string> = {
  '--container-medium': '37.5rem',
  '--container-expanded': '52.5rem',
  '--container-columns': '34rem',
  '--container-header': '62rem',
  '--stage-min-height': '31.25rem',
};

const settle = (ms = 25): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

/** Until the history has had its `popstate`: jsdom sends it a task later. */
const popped = (): Promise<void> =>
  new Promise((resolve) => {
    window.addEventListener(
      'popstate',
      () => {
        resolve();
      },
      { once: true },
    );
  });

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
  root.removeAttribute('style');
  page.width = 0;
  page.height = 0;
  await settle();
});

describe('a hand-over on its own', () => {
  it('closes at once and does what follows once no step back of ours is on its way', async () => {
    const handoff = new DrawerHandoff();
    const close = vi.fn();
    const then = vi.fn();
    handoff.start(close, then);
    expect(close).toHaveBeenCalledOnce();
    expect(then).not.toHaveBeenCalled();
    expect(handoff.pending).toBe(true);
    await tick();
    expect(then).toHaveBeenCalledOnce();
    expect(handoff.pending).toBe(false);
  });

  it('waits for the step back of ours, and does nothing once given up meanwhile', async () => {
    history.pushState({ step: 1 }, '');
    const handoff = new DrawerHandoff();
    const then = vi.fn();
    const back = popped();
    handoff.start(() => {
      stepBack();
    }, then);
    await tick();
    expect(then).not.toHaveBeenCalled();
    expect(handoff.cancel()).toBe(true);
    expect(handoff.pending).toBe(false);
    await back;
    await settle();
    expect(then).not.toHaveBeenCalled();
    expect(handoff.cancel()).toBe(false);
  });

  it('gives up the one before when another starts', async () => {
    const handoff = new DrawerHandoff();
    const first = vi.fn();
    const second = vi.fn();
    handoff.start(() => undefined, first);
    handoff.start(() => undefined, second);
    await tick();
    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledOnce();
  });
});

describe("the shell's drawer handing over to the settings", () => {
  /** The settings asked for from the open drawer; `back`, the drawer's entry going. */
  async function fromDrawer(): Promise<{ back: Promise<void> }> {
    root.style.fontSize = '16px';
    for (const [name, value] of Object.entries(BOUNDARIES)) root.style.setProperty(name, value);
    page.width = 390;
    page.height = 844;
    const made = setup();
    render(DrawerHandoffHarness, { workspace: made.workspace });
    await fireEvent.click(await screen.findByTestId('open-sidebar'));
    const drawer = await screen.findByRole('dialog');
    await waitFor(() => {
      expect(isOverlayEntry(history.state)).toBe(true);
    });
    const back = popped();
    await fireEvent.click(within(drawer).getByTestId('open-settings'));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    // The drawer is closed and its entry is on its way out: the hand-over waits.
    expect(screen.getByTestId('harness-settings-open')).toHaveTextContent('false');
    return { back };
  }

  it('opens the settings once the entry of the drawer is gone', async () => {
    const { back } = await fromDrawer();
    await back;
    await waitFor(() => {
      expect(screen.getByTestId('harness-settings-open')).toHaveTextContent('true');
    });
  });

  it('opens nothing when Escape comes before the entry is gone', async () => {
    const { back } = await fromDrawer();
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    await back;
    await settle(100);
    expect(screen.getByTestId('harness-settings-open')).toHaveTextContent('false');
    expect(screen.queryByTestId('settings-dialog')).toBeNull();
  });

  it('opens nothing for the page when the shell goes before the entry is gone', async () => {
    const { back } = await fromDrawer();
    await fireEvent.click(screen.getByTestId('harness-hide-shell'));
    await back;
    await settle(100);
    expect(screen.getByTestId('harness-settings-open')).toHaveTextContent('false');
  });

  it('opens nothing over what was opened while it waited', async () => {
    const { back } = await fromDrawer();
    const other = document.body.appendChild(document.createElement('div'));
    other.setAttribute('aria-modal', 'true');
    try {
      await back;
      await settle(100);
      expect(screen.getByTestId('harness-settings-open')).toHaveTextContent('false');
    } finally {
      other.remove();
    }
  });

  it('beside the page, with no drawer to wait for, opens the settings at once, whatever is open', async () => {
    render(DrawerHandoffHarness, { workspace: setup().workspace });
    const other = document.body.appendChild(document.createElement('div'));
    other.setAttribute('aria-modal', 'true');
    try {
      const [settings] = (await screen.findAllByTestId('open-settings')).filter(
        (button) => button.closest('[hidden]') === null,
      );
      if (!settings) throw new Error('no settings button shown');
      await fireEvent.click(settings);
      expect(screen.getByTestId('harness-settings-open')).toHaveTextContent('true');
    } finally {
      other.remove();
    }
  });
});
