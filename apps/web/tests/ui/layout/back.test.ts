/**
 * "Back" closes what is open. An entry is added when something opens, taken
 * out again when it is closed another way, and left to the router when the
 * reader goes somewhere else from inside it.
 */
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { cardIdOf, Router } from '../../../src/app/router.svelte.ts';
import { afterOwnSteps, isOverlayEntry, stepBack } from '$lib/layout/back.svelte.ts';

import { overlay, type Overlay } from './overlay-host.svelte.ts';

/** Lets a `history.back()` and its `popstate` happen. */
const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 20));

const nextPop = (): Promise<void> =>
  new Promise((resolve) => {
    window.addEventListener(
      'popstate',
      () => {
        resolve();
      },
      { once: true },
    );
  });

let made: Overlay[] = [];
const open = (): Overlay => {
  const one = overlay();
  made.push(one);
  one.open = true;
  flushSync();
  return one;
};

beforeEach(() => {
  history.replaceState(null, '', '/w/t/boards/b/v');
});

afterEach(async () => {
  for (const one of made) one.destroy();
  made = [];
  await settle();
});

describe('closing on back', () => {
  it('adds one entry when something opens, and "back" closes it', async () => {
    const before = history.length;
    const sheet = open();
    expect(history.length).toBe(before + 1);
    expect(location.pathname).toBe('/w/t/boards/b/v');
    history.back();
    await settle();
    expect(sheet.open).toBe(false);
    expect(sheet.closedByBack).toBe(1);
  });

  it('takes its entry back out when it is closed another way', async () => {
    const sheet = open();
    sheet.open = false;
    flushSync();
    await settle();
    expect(sheet.closedByBack).toBe(0);
    // The next "back" is the reader's own: nothing of ours is closed by it.
    const other = open();
    other.open = false;
    flushSync();
    await settle();
    expect(other.closedByBack).toBe(0);
  });

  it('closes what was opened last first', async () => {
    const card = open();
    const sheet = open();
    history.back();
    await settle();
    expect([card.open, sheet.open]).toEqual([true, false]);
    history.back();
    await settle();
    expect(card.open).toBe(false);
  });
});

describe('going somewhere else from inside a drawer', () => {
  it('puts the new address in place of the drawer\'s entry, so "back" is one step', async () => {
    const router = new Router('');
    const stop = router.listen();
    const drawer = open();
    router.openContainer({ id: 'other', workspaceId: 't', kind: 'board' });
    drawer.open = false;
    flushSync();
    await settle();
    expect(location.pathname).toBe('/w/t/boards/other');
    expect(drawer.closedByBack).toBe(0);

    // One step back is where the reader was before opening the drawer.

    history.back();
    await settle();
    expect(location.pathname).toBe('/w/t/boards/b/v');
    expect(router.route).toMatchObject({ boardId: 'b', viewId: 'v' });
    stop();
  });

  it('leaves the address alone when a sheet over a card closes on "back"', async () => {
    const router = new Router('');
    const stop = router.listen();
    router.openCard('c');
    const sheet = open();
    history.back();
    await settle();
    expect(sheet.open).toBe(false);
    expect(cardIdOf(router.route)).toBe('c');
    expect(location.pathname).toBe('/w/t/boards/b/v/c');
    // The next "back" closes the card.
    history.back();
    await settle();
    expect(cardIdOf(router.route)).toBeUndefined();
    stop();
  });

  it('cleans up all stacked overlay history entries (fvociOverlay >= 2) when navigating away', async () => {
    const router = new Router('');
    const stop = router.listen();
    const drawer = open();
    const sheet = open();
    await settle();

    router.openContainer({ id: 'other', workspaceId: 't', kind: 'board' });
    sheet.open = false;
    drawer.open = false;
    flushSync();
    await settle();
    expect(location.pathname).toBe('/w/t/boards/other');
    expect(isOverlayEntry(history.state)).toBe(false);

    // One single Back returns straight to the original view, with no stranded overlay entry!
    history.back();
    await settle();
    expect(location.pathname).toBe('/w/t/boards/b/v');
    expect(isOverlayEntry(history.state)).toBe(false);
    expect(router.route).toMatchObject({ kind: 'board', boardId: 'b', viewId: 'v' });
    stop();
  });
});

describe('opening right after closing', () => {
  // A step back happens later. An entry added before it arrived can be counted
  // from the wrong place by the browser, and the next thing to close then
  // takes the reader a step too far. So nothing is written while a step of
  // ours is on its way.
  it('adds the entry of the next one only when the step back of the first has arrived', async () => {
    const first = open();
    await settle();
    const pushed = vi.spyOn(history, 'pushState');
    const arrived = vi.fn();
    window.addEventListener('popstate', arrived, { once: true });

    first.open = false;
    const second = open();
    // The step back of the first is under way: nothing is added yet.
    expect(pushed).not.toHaveBeenCalled();
    expect(arrived).not.toHaveBeenCalled();

    await settle();
    expect(arrived).toHaveBeenCalledTimes(1);
    expect(pushed).toHaveBeenCalledTimes(1);
    expect(second.open).toBe(true);
    expect(second.closedByBack).toBe(0);

    // "Back" closes the second, and only that.
    history.back();
    await settle();
    expect(second.open).toBe(false);
    expect(second.closedByBack).toBe(1);
    expect(location.pathname).toBe('/w/t/boards/b/v');
    pushed.mockRestore();
  });

  it('adds nothing for one that closed again before its turn came, and takes nothing back for it', async () => {
    const first = open();
    await settle();
    const pushed = vi.spyOn(history, 'pushState');
    const back = vi.spyOn(history, 'back');

    first.open = false;
    const second = open();
    second.open = false;
    flushSync();
    await settle();
    expect(pushed).not.toHaveBeenCalled();
    // One step back: that of the first.
    expect(back).toHaveBeenCalledTimes(1);

    // Nothing of ours is left in the way of the reader's own "back".
    const third = open();
    await settle();
    history.back();
    await settle();
    expect(third.closedByBack).toBe(1);
    pushed.mockRestore();
    back.mockRestore();
  });

  it('keeps a card open when a sheet in it closes and another opens at once, and one "back" then closes the card', async () => {
    const router = new Router('');
    const stop = router.listen();
    router.openCard('c');
    const menu = open();
    await settle();

    menu.open = false;
    const next = open();
    await settle();
    next.open = false;
    flushSync();
    await settle();
    expect(cardIdOf(router.route)).toBe('c');
    expect(location.pathname).toBe('/w/t/boards/b/v/c');

    history.back();
    await settle();
    expect(cardIdOf(router.route)).toBeUndefined();
    expect(location.pathname).toBe('/w/t/boards/b/v');
    stop();
  });

  it('writes an address the reader went to only after the step back of a sheet that just closed', async () => {
    const router = new Router('');
    const stop = router.listen();
    const sheet = open();
    await settle();
    const pushed = vi.spyOn(history, 'pushState');

    sheet.open = false;
    flushSync();
    router.openView('other');
    // The screen follows at once; the address waits for the step back.
    expect(router.route).toMatchObject({ kind: 'board', viewId: 'other' });
    expect(pushed).not.toHaveBeenCalled();
    expect(location.pathname).toBe('/w/t/boards/b/v');

    await settle();
    expect(pushed).toHaveBeenCalledTimes(1);
    expect(location.pathname).toBe('/w/t/boards/b/other');
    expect(router.route).toMatchObject({ kind: 'board', viewId: 'other' });

    // One step back is the view the reader came from.
    history.back();
    await settle();
    expect(location.pathname).toBe('/w/t/boards/b/v');
    expect(router.route).toMatchObject({ kind: 'board', viewId: 'v' });
    pushed.mockRestore();
    stop();
  });

  it('holds subsequent view/overlay writes until closeCard() history.back() completes (W2.2)', async () => {
    const router = new Router('');
    const stop = router.listen();
    router.openCard('c');
    await settle();

    router.closeCard();
    // Immediately closed on the route, before popstate fires:
    expect(cardIdOf(router.route)).toBeUndefined();
    // Opening another view or overlay right after closeCard() is not clobbered by closeCard's popstate:
    router.openView('other');
    const sheet = open();
    await settle();
    await settle();
    expect(sheet.open).toBe(true);
    expect(sheet.closedByBack).toBe(0);
    expect(location.pathname).toBe('/w/t/boards/b/other');
    expect(router.route).toMatchObject({ kind: 'board', viewId: 'other' });
    stop();
  });

  it('closes a card that was opened and closed while its address was still waiting', async () => {
    const router = new Router('');
    const stop = router.listen();
    const sheet = open();
    await settle();

    sheet.open = false;
    flushSync();
    router.openCard('c');
    router.closeCard();
    await settle();
    await settle();
    expect(cardIdOf(router.route)).toBeUndefined();
    expect(location.pathname).toBe('/w/t/boards/b/v');
    stop();
  });

  it('peels one layer at a time through Card A -> Card B -> overlay -> overlay and exits cleanly on closeCard()', async () => {
    const router = new Router('');
    const stop = router.listen();
    router.openCard('c1');
    router.openCard('c2');
    const viewer = open();
    const detail = open();
    await settle();
    expect(isOverlayEntry(history.state)).toBe(true);

    // 1st Back: closes top overlay (`detail`), leaving `viewer` over Card B.
    history.back();
    await settle();
    expect([viewer.open, detail.open]).toEqual([true, false]);
    expect(cardIdOf(router.route)).toBe('c2');

    // 2nd Back: closes `viewer`, leaving Card B open.
    history.back();
    await settle();
    expect(viewer.open).toBe(false);
    expect(cardIdOf(router.route)).toBe('c2');
    expect(location.pathname).toBe('/w/t/boards/b/v/c2');

    // 3rd Back: returns from Card B to Card A.
    history.back();
    await settle();
    expect(cardIdOf(router.route)).toBe('c1');
    expect(location.pathname).toBe('/w/t/boards/b/v/c1');

    // Forward back to Card B, open an overlay, then closeCard() clears overlay + both cards in one jump.
    history.forward();
    await settle();
    expect(cardIdOf(router.route)).toBe('c2');
    const sheet = open();
    await settle();

    router.closeCard();
    sheet.open = false;
    flushSync();
    await settle();
    await settle();
    expect(cardIdOf(router.route)).toBeUndefined();
    expect(location.pathname).toBe('/w/t/boards/b/v');
    expect(isOverlayEntry(history.state)).toBe(false);
    stop();
  });

  it('serializes simultaneous overlay closes in one flush so both overlay history entries are removed', async () => {
    const router = new Router('');
    const stop = router.listen();
    const outer = open();
    const inner = open();
    await settle();
    expect(isOverlayEntry(history.state)).toBe(true);

    // Close both overlays synchronously in the same flush (e.g. closing narrow BodyVersions while reading a version).
    outer.open = false;
    inner.open = false;
    flushSync();
    await settle();
    await settle();

    expect(isOverlayEntry(history.state)).toBe(false);
    expect(location.pathname).toBe('/w/t/boards/b/v');
    expect(outer.closedByBack).toBe(0);
    expect(inner.closedByBack).toBe(0);

    // Subsequent navigation writes cleanly on top of the settled base entry.
    router.openView('v2');
    await settle();
    expect(location.pathname).toBe('/w/t/boards/b/v2');
    history.back();
    await settle();
    expect(location.pathname).toBe('/w/t/boards/b/v');
    stop();
  });

  it('releases queued writes after WAIT_LIMIT when popstate never arrives', () => {
    const router = new Router('');
    const stop = router.listen();
    const sheet = open();
    vi.useFakeTimers();
    const backSpy = vi.spyOn(history, 'back').mockImplementation(() => {
      // Simulate a step back whose popstate never fires (e.g. history boundary).
    });
    try {
      sheet.open = false;
      flushSync();
      router.openView('other');
      expect(location.pathname).toBe('/w/t/boards/b/v');

      vi.advanceTimersByTime(1999);
      expect(location.pathname).toBe('/w/t/boards/b/v');

      vi.advanceTimersByTime(1);
      expect(location.pathname).toBe('/w/t/boards/b/other');

      // Router #writes is unlocked too, so subsequent popstate navigation works.
      history.pushState(null, '', '/w/t/boards/b/third');
      window.dispatchEvent(new PopStateEvent('popstate'));
      expect(router.route).toMatchObject({ kind: 'board', viewId: 'third' });
    } finally {
      backSpy.mockRestore();
      vi.useRealTimers();
      stop();
    }
  });

  it('does not over-step past the board when an overlay closes in the same task as closeCard() (P2 / SF-4)', async () => {
    history.replaceState(null, '', '/start');
    history.pushState(null, '', '/w/t/boards/b/v');
    const router = new Router('');
    const stop = router.listen();
    try {
      router.openCard('c1');
      const outer = open();
      const inner = open();
      await settle();

      // Inner overlay starts stepping back (ownSteps = 1), closeCard() queues behind it,
      // and outer overlay closes in the same task — its queued removal step must be cancelled
      // rather than firing after closeCard() and over-stepping to /start.
      outer.open = true;
      inner.open = false;
      flushSync();
      router.closeCard();
      outer.open = false;
      flushSync();

      await settle();
      await settle();
      await settle();

      expect(cardIdOf(router.route)).toBeUndefined();
      expect(location.pathname).toBe('/w/t/boards/b/v');
      expect(isOverlayEntry(history.state)).toBe(false);

      // Next user Back leaves the board cleanly for /start.
      const popped = nextPop();
      history.back();
      await popped;
      expect(location.pathname).toBe('/start');
    } finally {
      stop();
    }
  });

  it('does not revert openView() when a sibling overlay closes in the same task (P6 / SF-4)', async () => {
    const router = new Router('');
    const stop = router.listen();
    try {
      const outer = open();
      const inner = open();
      await settle();

      inner.open = false;
      flushSync();
      router.openView('v2');
      outer.open = false;
      flushSync();

      await settle();
      await settle();
      await settle();

      expect(location.pathname).toBe('/w/t/boards/b/v2');
      expect(router.route).toMatchObject({ kind: 'board', viewId: 'v2' });
      expect(isOverlayEntry(history.state)).toBe(false);

      // One Back goes straight back to v without any leftover overlay entry.
      const popped = nextPop();
      history.back();
      await popped;
      expect(location.pathname).toBe('/w/t/boards/b/v');
    } finally {
      stop();
    }
  });

  it('closes a card cleanly after page reload over an overlay entry and lets the next Back leave (M5)', async () => {
    history.replaceState(null, '', '/start');
    history.pushState(null, '', '/w/t/boards/b/v');
    history.pushState({ fvociCardDepth: 1, fvociCardFromBoard: true }, '', '/w/t/boards/b/v/c1');
    // Reloading over an overlay entry leaves `opened` empty while `history.state` still carries fvociOverlay.
    history.pushState(
      { fvociCardDepth: 1, fvociCardFromBoard: true, fvociOverlay: 1 },
      '',
      '/w/t/boards/b/v/c1',
    );

    const router = new Router('');
    const stop = router.listen();
    try {
      const popped = nextPop();
      router.closeCard();
      await popped;
      expect(location.pathname).toBe('/w/t/boards/b/v');
      expect(cardIdOf(router.route)).toBeUndefined();
      expect(isOverlayEntry(history.state)).toBe(false);

      const leftBoard = nextPop();
      history.back();
      await leftBoard;
      expect(location.pathname).toBe('/start');
    } finally {
      stop();
    }
  });

  it('runs stepBackThen write ahead of subsequent writes queued behind go() over stacked overlays (M6)', async () => {
    const router = new Router('');
    const stop = router.listen();
    const order: string[] = [];
    const replaceOrig = history.replaceState.bind(history);
    const replaceSpy = vi.spyOn(history, 'replaceState').mockImplementation((...args) => {
      order.push(`replace:${String(args[2])}`);
      replaceOrig(...args);
    });
    try {
      const outer = open();
      const inner = open();
      await settle();

      // Navigating over 2 overlays triggers stepBackThen(1, replaceState('/w/t/boards/other')).
      router.openContainer({ id: 'other', workspaceId: 't', kind: 'board' });
      // Any write queued immediately after go() must run AFTER stepBackThen's replaceState.
      afterOwnSteps(() => {
        order.push('after-go');
      });
      inner.open = false;
      outer.open = false;
      flushSync();

      await settle();
      await settle();

      expect(order).toEqual(['replace:/w/t/boards/other', 'after-go']);
      expect(location.pathname).toBe('/w/t/boards/other');
    } finally {
      replaceSpy.mockRestore();
      stop();
    }
  });

  it('executes a stepBack triggered during queue draining immediately without waiting for WAIT_LIMIT (M7)', () => {
    vi.useFakeTimers();
    let backs = 0;
    const backSpy = vi.spyOn(history, 'back').mockImplementation(() => {
      backs += 1;
    });
    try {
      // First stepBack is in flight (ownSteps = 1).
      stepBack(1);
      expect(backs).toBe(1);

      // Queue a drained write that itself triggers another stepBack, plus a trailing write behind it.
      let trailingRan = false;
      afterOwnSteps(() => {
        stepBack(1);
      });
      afterOwnSteps(() => {
        trailingRan = true;
      });
      expect(backs).toBe(1);

      // When the first popstate arrives, runWaiting drains (`draining = true`) and must run the
      // nested stepBack immediately rather than deferring behind `waiting` until WAIT_LIMIT.
      window.dispatchEvent(new PopStateEvent('popstate'));
      expect(backs).toBe(2);
      expect(trailingRan).toBe(false);

      // Resolving the second popstate drains the trailing write immediately (0 ms timer advance).
      window.dispatchEvent(new PopStateEvent('popstate'));
      expect(trailingRan).toBe(true);
    } finally {
      backSpy.mockRestore();
      vi.useRealTimers();
    }
  });

  it('replaces the underlying entry when go(..., { replace: true }) runs over entered overlays (M17)', async () => {
    history.replaceState(null, '', '/start');
    history.pushState(null, '', '/w/t/boards/b/v');
    const router = new Router('');
    const stop = router.listen();
    try {
      const outer = open();
      const inner = open();
      await settle();

      router.go({ workspaceId: 't', boardId: 'b', viewId: 'v2' }, { replace: true });
      inner.open = false;
      outer.open = false;
      flushSync();

      await settle();
      await settle();
      expect(location.pathname).toBe('/w/t/boards/b/v2');
      expect(isOverlayEntry(history.state)).toBe(false);

      // Because /w/t/boards/b/v was replaced (not kept beneath the overlays), one Back lands on /start.
      const popped = nextPop();
      history.back();
      await popped;
      expect(location.pathname).toBe('/start');
    } finally {
      stop();
    }
  });

  it('flushes coalesced board search onto the board entry before an overlay pushes over it', async () => {
    const router = new Router('');
    router.setActiveUser('user-1');
    const stop = router.listen();
    try {
      // Type into board search (coalesced on a 350 ms timer, not yet stamped), then immediately open drawer overlay.
      router.setBoardSearch('Write in the body');
      const drawer = open();
      await settle();

      // Navigate away from inside the drawer: drawer entry is replaced, board entry beneath must keep the search.
      router.openContainer({ id: 'other', workspaceId: 't', kind: 'board' });
      drawer.open = false;
      flushSync();
      await settle();
      expect(location.pathname).toBe('/w/t/boards/other');

      const popped = nextPop();
      history.back();
      await popped;
      expect(location.pathname).toBe('/w/t/boards/b/v');
      expect(router.boardSearch).toBe('Write in the body');
      expect(router.boardSearchUser).toBe('user-1');
    } finally {
      stop();
    }
  });
});
