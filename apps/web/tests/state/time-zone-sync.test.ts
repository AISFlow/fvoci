/**
 * The time zone of who leaves it to follow the device (`state/time-zone-sync.svelte.ts`):
 * the server is told the device's zone, the choice is kept apart, and a zone picked by
 * hand is not written over.
 */
import { flushSync } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { browserTimeZone } from '$lib/regional.ts';
import { BackendError } from '$lib/state/backend.ts';
import {
  chooseTimeZone,
  followsDeviceTimeZone,
  syncDeviceTimeZone,
  FOLLOWS_DEVICE,
} from '$lib/state/time-zone-sync.svelte.ts';
import { Workspace } from '$lib/state/workspace.svelte.ts';

import { shownFollowingDeviceTimeZone } from './shown-with.svelte.ts';
import { browserTravelsTo, setup } from './support.ts';

/** A zone the device is not in (the tests run in several: `tools/test-zones.ts`). */
const ELSEWHERE = browserTimeZone() === 'America/Lima' ? 'Europe/Oslo' : 'America/Lima';

async function entered(timeZone: string, follows?: boolean) {
  const made = setup();
  await made.backend.patchSettings({ timeZone });
  if (follows) await made.backend.patchScreenState({ [FOLLOWS_DEVICE]: '1' });
  await made.workspace.load();
  return made;
}

describe("the device's time zone", () => {
  it('is told to the server for who never set one, and "Automatic" is kept as chosen', async () => {
    const { workspace, backend } = await entered('auto');
    expect(await syncDeviceTimeZone(workspace)).toBe(true);
    expect((await backend.settings()).timeZone).toBe(browserTimeZone());
    expect((await backend.screenState())[FOLLOWS_DEVICE]).toBe('1');
    expect(followsDeviceTimeZone(workspace)).toBe(true);
    // Once for the workspace: a second time tells nothing.
    expect(await syncDeviceTimeZone(workspace)).toBe(false);
  });

  it('is told again where the reader follows the device and the zone kept is another', async () => {
    const { workspace, backend } = await entered(ELSEWHERE, true);
    expect(await syncDeviceTimeZone(workspace)).toBe(true);
    expect((await backend.settings()).timeZone).toBe(browserTimeZone());
    expect(followsDeviceTimeZone(workspace)).toBe(true);
  });

  it('is not told over a zone picked by hand', async () => {
    const { workspace, backend } = await entered(ELSEWHERE);
    expect(await syncDeviceTimeZone(workspace)).toBe(false);
    expect((await backend.settings()).timeZone).toBe(ELSEWHERE);
    expect(followsDeviceTimeZone(workspace)).toBe(false);
  });

  it('is what "Automatic" picks, and a zone picked by hand ends following it', async () => {
    const { workspace, backend } = await entered(ELSEWHERE);
    await syncDeviceTimeZone(workspace);

    await chooseTimeZone(workspace, 'auto');
    expect(followsDeviceTimeZone(workspace)).toBe(true);
    expect((await backend.settings()).timeZone).toBe(browserTimeZone());
    expect((await backend.screenState())[FOLLOWS_DEVICE]).toBe('1');

    await chooseTimeZone(workspace, ELSEWHERE);
    expect(followsDeviceTimeZone(workspace)).toBe(false);
    expect((await backend.settings()).timeZone).toBe(ELSEWHERE);
    expect((await backend.screenState())[FOLLOWS_DEVICE]).toBeUndefined();
  });

  it('stays as it was where the server refuses the change', async () => {
    const { workspace, backend } = await entered(ELSEWHERE);
    await syncDeviceTimeZone(workspace);
    backend.failNext('patchSettings', new BackendError(500));
    await chooseTimeZone(workspace, 'auto');
    expect(followsDeviceTimeZone(workspace)).toBe(false);
    expect(workspace.settings.timeZone).toBe(ELSEWHERE);
    expect((await backend.screenState())[FOLLOWS_DEVICE]).toBeUndefined();
  });

  describe('of a device that travels while the page is open', () => {
    afterEach(() => {
      vi.restoreAllMocks();
      Reflect.deleteProperty(document, 'visibilityState');
    });

    /** The page is shown again after it was hidden. */
    function pageIsShown(): void {
      Object.defineProperty(document, 'visibilityState', { value: 'visible', configurable: true });
      document.dispatchEvent(new Event('visibilitychange'));
      flushSync();
    }

    it('is told again to the server and to what shows it, for who follows the device', async () => {
      const { workspace, backend } = await entered('auto');
      workspace.entered = 'ready';
      browserTravelsTo('Asia/Seoul');
      const stop = shownFollowingDeviceTimeZone(workspace);
      // What the first entering does: the zone of the device is kept as the reader's.
      await vi.waitFor(async () => {
        expect((await backend.settings()).timeZone).toBe('Asia/Seoul');
      });
      expect(workspace.regional.timeZone).toBe('Asia/Seoul');
      expect(followsDeviceTimeZone(workspace)).toBe(true);

      browserTravelsTo('America/Lima');
      pageIsShown();
      await vi.waitFor(async () => {
        expect((await backend.settings()).timeZone).toBe('America/Lima');
      });
      expect(workspace.regional.timeZone).toBe('America/Lima');
      expect(followsDeviceTimeZone(workspace)).toBe(true);
      stop();
    });

    it('is told for a reader who chose Automatic once and has the zone of an earlier journey kept', async () => {
      const { workspace, backend } = await entered('Europe/Oslo', true);
      workspace.entered = 'ready';
      browserTravelsTo('Asia/Seoul');
      const stop = shownFollowingDeviceTimeZone(workspace);
      await vi.waitFor(async () => {
        expect((await backend.settings()).timeZone).toBe('Asia/Seoul');
      });
      browserTravelsTo('America/Lima');
      pageIsShown();
      await vi.waitFor(async () => {
        expect((await backend.settings()).timeZone).toBe('America/Lima');
      });
      expect(workspace.regional.timeZone).toBe('America/Lima');
      stop();
    });

    it('is told too where another reader of the zone read the journey first', async () => {
      const { workspace, backend } = await entered('auto');
      workspace.entered = 'ready';
      browserTravelsTo('Asia/Seoul');
      const stop = shownFollowingDeviceTimeZone(workspace);
      await vi.waitFor(async () => {
        expect((await backend.settings()).timeZone).toBe('Asia/Seoul');
      });

      // The device is in Lima. Before the page is shown again, a setting of another kind
      // is changed, and `regional` (a second reader of the zone) is worked out anew: it
      // reads the new zone first, and the sync, which read the old one, must still be told.
      browserTravelsTo('America/Lima');
      workspace.settings = { ...workspace.settings, hourCycle: 'h23' };
      expect(workspace.regional.hourCycle).toBe('h23');
      pageIsShown();
      await vi.waitFor(async () => {
        expect((await backend.settings()).timeZone).toBe('America/Lima');
      });
      expect(workspace.regional.timeZone).toBe('America/Lima');
      stop();
    });

    it('leaves a zone picked by hand where it is, wherever the device goes', async () => {
      const { workspace, backend } = await entered('Europe/Oslo');
      workspace.entered = 'ready';
      browserTravelsTo('Asia/Seoul');
      const stop = shownFollowingDeviceTimeZone(workspace);
      await vi.waitFor(() => {
        expect(followsDeviceTimeZone(workspace)).toBe(false);
      });
      browserTravelsTo('America/Lima');
      pageIsShown();
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect((await backend.settings()).timeZone).toBe('Europe/Oslo');
      expect(workspace.regional.timeZone).toBe('Europe/Oslo');
      stop();
    });

    it('serializes A -> B -> A bounce while patchSettings(B) is in flight so settings settle back on A', async () => {
      const { workspace, backend } = await entered('Asia/Seoul', true);
      browserTravelsTo('Asia/Seoul');
      expect(await syncDeviceTimeZone(workspace)).toBe(false);

      const origPatch = backend.patchSettings.bind(backend);
      let releaseB: (() => void) | undefined;
      vi.spyOn(backend, 'patchSettings').mockImplementation(async (patch) => {
        if (patch.timeZone === 'America/Lima' && !releaseB) {
          await new Promise<void>((resolve) => {
            releaseB = resolve;
          });
        }
        return origPatch(patch);
      });

      // Travel A -> B: auto-sync starts `patchSettings({ timeZone: 'America/Lima' })`.
      browserTravelsTo('America/Lima');
      const firstSync = syncDeviceTimeZone(workspace);
      await vi.waitFor(() => {
        expect(releaseB).toBeDefined();
      });

      // Bounce back B -> A before B's response arrives.
      browserTravelsTo('Asia/Seoul');
      const secondSync = syncDeviceTimeZone(workspace);

      // Now let B finish; serialized follow-up must re-sync back to 'Asia/Seoul'.
      releaseB?.();
      await Promise.all([firstSync, secondSync]);

      expect(workspace.settings.timeZone).toBe('Asia/Seoul');
      expect(workspace.regional.timeZone).toBe('Asia/Seoul');
      expect((await backend.settings()).timeZone).toBe('Asia/Seoul');
    });

    it('serializes manual choice behind an in-flight auto-sync PATCH so the server ends up with the manual zone', async () => {
      const { workspace, backend } = await entered('Asia/Seoul', true);
      browserTravelsTo('America/Lima');

      const origPatch = backend.patchSettings.bind(backend);
      const patchOrder: (string | null | undefined)[] = [];
      let releaseAutoPatch: (() => void) | undefined;
      let autoIntercepted = false;
      vi.spyOn(backend, 'patchSettings').mockImplementation(async (patch) => {
        patchOrder.push(patch.timeZone);
        if (patch.timeZone === 'America/Lima' && !autoIntercepted) {
          autoIntercepted = true;
          await new Promise<void>((resolve) => {
            releaseAutoPatch = resolve;
          });
        }
        return origPatch(patch);
      });

      const inFlightAuto = syncDeviceTimeZone(workspace);
      await vi.waitFor(() => {
        expect(releaseAutoPatch).toBeDefined();
      });

      // User manually picks 'Europe/Oslo' while auto-sync to 'America/Lima' is still in flight.
      const manualChoice = chooseTimeZone(workspace, 'Europe/Oslo');
      // Optimistic state updates immediately, before the manual PATCH is sent.
      expect(workspace.settings.timeZone).toBe('Europe/Oslo');
      expect(workspace.regional.timeZone).toBe('Europe/Oslo');
      expect(followsDeviceTimeZone(workspace)).toBe(false);
      expect(patchOrder).toEqual(['America/Lima']);

      // Delayed auto-sync PATCH completes on the server first; manual PATCH runs right after.
      releaseAutoPatch?.();
      expect(await inFlightAuto).toBe(false);
      await manualChoice;

      expect(patchOrder).toEqual(['America/Lima', 'Europe/Oslo']);
      expect(workspace.settings.timeZone).toBe('Europe/Oslo');
      expect(workspace.regional.timeZone).toBe('Europe/Oslo');
      expect((await backend.settings()).timeZone).toBe('Europe/Oslo');
      expect((await backend.screenState())[FOLLOWS_DEVICE]).toBeUndefined();
      expect(followsDeviceTimeZone(workspace)).toBe(false);
    });

    it('clears persisted FOLLOWS_DEVICE across rapid consecutive manual picks so a later session keeps the latest manual zone', async () => {
      const { workspace, backend } = await entered('Asia/Seoul', true);
      browserTravelsTo('Asia/Seoul');
      await syncDeviceTimeZone(workspace);
      expect(followsDeviceTimeZone(workspace)).toBe(true);
      expect((await backend.screenState())[FOLLOWS_DEVICE]).toBe('1');

      // Two rapid manual picks without awaiting the first: Oslo -> Lima.
      const firstPick = chooseTimeZone(workspace, 'Europe/Oslo');
      const secondPick = chooseTimeZone(workspace, 'America/Lima');
      await Promise.all([firstPick, secondPick]);

      expect(followsDeviceTimeZone(workspace)).toBe(false);
      expect(workspace.settings.timeZone).toBe('America/Lima');
      expect((await backend.settings()).timeZone).toBe('America/Lima');
      expect((await backend.screenState())[FOLLOWS_DEVICE]).toBeUndefined();

      // Subsequent session on a fresh Workspace instance must NOT overwrite 'America/Lima'.
      browserTravelsTo('Asia/Seoul');
      const nextSession = new Workspace({ backend, locale: () => 'en' });
      await nextSession.load();
      expect(await syncDeviceTimeZone(nextSession)).toBe(false);
      expect(nextSession.settings.timeZone).toBe('America/Lima');
      expect(followsDeviceTimeZone(nextSession)).toBe(false);
      nextSession.close();
    });

    it('restores follows and re-triggers syncDeviceTimeZone when a manual pick fails while following the device', async () => {
      const { workspace, backend } = await entered('Asia/Seoul', true);
      browserTravelsTo('Asia/Seoul');
      await syncDeviceTimeZone(workspace);
      expect(followsDeviceTimeZone(workspace)).toBe(true);

      // Device travels to Lima right before/during a manual pick to Oslo that the server refuses.
      browserTravelsTo('America/Lima');
      backend.failNext('patchSettings', new BackendError(500));
      await chooseTimeZone(workspace, 'Europe/Oslo');

      expect(followsDeviceTimeZone(workspace)).toBe(true);
      await vi.waitFor(async () => {
        expect((await backend.settings()).timeZone).toBe('America/Lima');
      });
      expect(workspace.settings.timeZone).toBe('America/Lima');
      expect(workspace.regional.timeZone).toBe('America/Lima');
      expect((await backend.screenState())[FOLLOWS_DEVICE]).toBe('1');
    });

    it('caps auto-sync loop iterations when the device zone mutates on every read', async () => {
      const { workspace, backend } = await entered('Asia/Seoul', true);
      let counter = 0;
      const zones = ['America/Lima', 'Europe/Oslo', 'Pacific/Auckland', 'America/New_York'];
      const origPatch = backend.patchSettings.bind(backend);
      const patchSpy = vi.spyOn(backend, 'patchSettings').mockImplementation(async (patch) => {
        counter += 1;
        browserTravelsTo(zones[counter % zones.length] ?? 'UTC');
        return origPatch(patch);
      });

      browserTravelsTo('America/Lima');
      await syncDeviceTimeZone(workspace);
      expect(patchSpy.mock.calls.length).toBeLessThanOrEqual(5);
    });

    it('persists FOLLOWS_DEVICE when rolling back to a superseded Automatic pick whose second manual pick fails', async () => {
      const { workspace, backend } = await entered('Europe/Oslo');
      browserTravelsTo('Asia/Seoul');
      await syncDeviceTimeZone(workspace);
      expect(followsDeviceTimeZone(workspace)).toBe(false);
      expect((await backend.screenState())[FOLLOWS_DEVICE]).toBeUndefined();

      const origPatch = backend.patchSettings.bind(backend);
      let releaseFirst: (() => void) | undefined;
      vi.spyOn(backend, 'patchSettings').mockImplementation(async (patch) => {
        if (patch.timeZone === 'Asia/Seoul' && !releaseFirst) {
          await new Promise<void>((resolve) => {
            releaseFirst = resolve;
          });
          return origPatch(patch);
        }
        if (patch.timeZone === 'America/Lima') {
          throw new BackendError(500);
        }
        return origPatch(patch);
      });

      const firstAuto = chooseTimeZone(workspace, 'auto');
      await vi.waitFor(() => {
        expect(releaseFirst).toBeDefined();
      });
      const secondManual = chooseTimeZone(workspace, 'America/Lima');

      releaseFirst?.();
      await Promise.all([firstAuto, secondManual]);

      expect(followsDeviceTimeZone(workspace)).toBe(true);
      expect(workspace.settings.timeZone).toBe('Asia/Seoul');
      expect((await backend.settings()).timeZone).toBe('Asia/Seoul');
      expect((await backend.screenState())[FOLLOWS_DEVICE]).toBe('1');
    });

    it('serializes rollback FOLLOWS_DEVICE persistence inside manualChain before a subsequent choice runs', async () => {
      const { workspace, backend } = await entered('Asia/Seoul', true);
      browserTravelsTo('Asia/Seoul');

      const origPatch = backend.patchSettings.bind(backend);
      const origScreenPatch = backend.patchScreenState.bind(backend);
      const events: string[] = [];
      let releaseFirst: (() => void) | undefined;
      let releaseRollbackScreen: (() => void) | undefined;

      vi.spyOn(backend, 'patchSettings').mockImplementation(async (patch) => {
        events.push(`settings:${patch.timeZone ?? ''}`);
        if (patch.timeZone === 'Europe/Oslo' && !releaseFirst) {
          await new Promise<void>((resolve) => {
            releaseFirst = resolve;
          });
          return origPatch(patch);
        }
        if (patch.timeZone === 'Asia/Seoul') {
          // Only fail the second pick ('auto' -> 'Asia/Seoul'), let the third ('auto') succeed.
          if (!releaseRollbackScreen) throw new BackendError(500);
        }
        return origPatch(patch);
      });

      vi.spyOn(backend, 'patchScreenState').mockImplementation(async (set, remove) => {
        const tag = remove?.includes(FOLLOWS_DEVICE) ? 'screen:delete' : 'screen:write';
        events.push(`${tag}:start`);
        if (tag === 'screen:delete' && !releaseRollbackScreen) {
          await new Promise<void>((resolve) => {
            releaseRollbackScreen = resolve;
          });
        }
        await origScreenPatch(set, remove);
        events.push(`${tag}:end`);
      });

      // 1. Manual 'Europe/Oslo' (succeeds while superseded), 2. 'auto' (fails -> rolls back to Oslo & deletes FOLLOWS_DEVICE).
      const p1 = chooseTimeZone(workspace, 'Europe/Oslo');
      await vi.waitFor(() => {
        expect(releaseFirst).toBeDefined();
      });
      const p2 = chooseTimeZone(workspace, 'auto');
      releaseFirst?.();

      await vi.waitFor(() => {
        expect(releaseRollbackScreen).toBeDefined();
      });

      // 3. While p2's rollback `patchScreenState({}, [FOLLOWS_DEVICE])` is still in flight, user picks 'auto' again.
      const p3 = chooseTimeZone(workspace, 'auto');
      expect(events).toEqual([
        'settings:Europe/Oslo',
        'settings:Asia/Seoul',
        'screen:delete:start',
      ]);

      releaseRollbackScreen?.();
      await Promise.all([p1, p2, p3]);

      expect(events).toEqual([
        'settings:Europe/Oslo',
        'settings:Asia/Seoul',
        'screen:delete:start',
        'screen:delete:end',
        'settings:Asia/Seoul',
        'screen:write:start',
        'screen:write:end',
      ]);
      expect(followsDeviceTimeZone(workspace)).toBe(true);
      expect((await backend.screenState())[FOLLOWS_DEVICE]).toBe('1');
    });

    it('persists FOLLOWS_DEVICE when Automatic supersedes a manual pick after an earlier FOLLOWS_DEVICE save failed', async () => {
      const thirdZone =
        browserTimeZone() === 'Pacific/Honolulu' ? 'Atlantic/Reykjavik' : 'Pacific/Honolulu';
      const { workspace, backend } = await entered(ELSEWHERE);
      await syncDeviceTimeZone(workspace);

      const orig = backend.patchScreenState.bind(backend);
      let failures = 1;
      vi.spyOn(backend, 'patchScreenState').mockImplementation(async (set, remove) => {
        if (failures-- > 0) throw new BackendError(500);
        return orig(set, remove);
      });

      // Settings saved, but the first FOLLOWS_DEVICE write fails.
      await chooseTimeZone(workspace, 'auto');
      expect((await backend.screenState())[FOLLOWS_DEVICE]).toBeUndefined();

      // User picks a manual zone and then Automatic again before the manual pick settles.
      const first = chooseTimeZone(workspace, thirdZone);
      const second = chooseTimeZone(workspace, 'auto');
      await Promise.all([first, second]);

      expect(followsDeviceTimeZone(workspace)).toBe(true);
      expect((await backend.screenState())[FOLLOWS_DEVICE]).toBe('1');
    });

    it('preserves server FOLLOWS_DEVICE when a manual pick is refused before initial screenState read settles (N3)', async () => {
      // Server has FOLLOWS_DEVICE='1', while `syncDeviceTimeZone` has not read `screenState` yet (`persistedFollows === 'unknown'`).
      const { workspace, backend } = await entered('Asia/Seoul', true);
      const patchScreenSpy = vi.spyOn(backend, 'patchScreenState');

      backend.failNext('patchSettings', new BackendError(500));
      await chooseTimeZone(workspace, 'Europe/Oslo');

      expect(workspace.settings.timeZone).toBe('Asia/Seoul');
      expect((await backend.screenState())[FOLLOWS_DEVICE]).toBe('1');
      expect(patchScreenSpy).not.toHaveBeenCalled();

      // Also verify when `syncDeviceTimeZone`'s initial `screenState()` is still in flight when the manual pick fails.
      const next = await entered('Asia/Seoul', true);
      next.workspace.entered = 'ready';
      browserTravelsTo('America/Lima');
      const origScreen = next.backend.screenState.bind(next.backend);
      let releaseInitialScreen: (() => void) | undefined;
      vi.spyOn(next.backend, 'screenState').mockImplementation(async () => {
        if (!releaseInitialScreen) {
          await new Promise<void>((resolve) => {
            releaseInitialScreen = resolve;
          });
        }
        return origScreen();
      });
      const nextPatchScreenSpy = vi.spyOn(next.backend, 'patchScreenState');

      const startupSync = syncDeviceTimeZone(next.workspace);
      await vi.waitFor(() => {
        expect(releaseInitialScreen).toBeDefined();
      });

      next.backend.failNext('patchSettings', new BackendError(500));
      const failedManual = chooseTimeZone(next.workspace, 'Europe/Oslo');
      releaseInitialScreen?.();
      await Promise.all([startupSync, failedManual]);

      expect((await next.backend.screenState())[FOLLOWS_DEVICE]).toBe('1');
      expect(nextPatchScreenSpy).not.toHaveBeenCalled();
      await vi.waitFor(async () => {
        expect((await next.backend.settings()).timeZone).toBe('America/Lima');
      });
      expect(followsDeviceTimeZone(next.workspace)).toBe(true);
      next.workspace.close();
    });
  });
});
