/**
 * The zone a device is in is read again when the page is shown or focused after the
 * browser's zone changed under it (`state/device-time-zone.svelte.ts`): what shows it
 * (`Workspace.regional`) follows, and only a change is told.
 */
import { flushSync } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { browserTravelsTo, setup } from './support.ts';
import { watched } from './watched.svelte.ts';

function pageIs(state: 'visible' | 'hidden'): void {
  Object.defineProperty(document, 'visibilityState', { value: state, configurable: true });
  document.dispatchEvent(new Event('visibilitychange'));
  flushSync();
}

function windowIsFocused(): void {
  window.dispatchEvent(new Event('focus'));
  flushSync();
}

afterEach(() => {
  vi.restoreAllMocks();
  Reflect.deleteProperty(document, 'visibilityState');
});

describe('the time zone of a device that is left to follow it', () => {
  it('is read again when the page is shown after the browser changed zone', () => {
    const { workspace } = setup();
    browserTravelsTo('Asia/Seoul');
    const seen: string[] = [];
    const stop = watched(() => seen.push(workspace.regional.timeZone));
    expect(seen).toEqual(['Asia/Seoul']);

    browserTravelsTo('America/Lima');
    pageIs('hidden');
    expect(seen, 'a page that is hidden is not asked').toEqual(['Asia/Seoul']);
    pageIs('visible');
    expect(seen).toEqual(['Asia/Seoul', 'America/Lima']);
    stop();
  });

  it('is read again when the window is focused, and nothing runs again for the same zone', () => {
    const { workspace } = setup();
    browserTravelsTo('Asia/Seoul');
    const seen: string[] = [];
    const stop = watched(() => seen.push(workspace.regional.timeZone));

    windowIsFocused();
    pageIs('visible');
    expect(seen, 'the same zone is no change').toEqual(['Asia/Seoul']);

    browserTravelsTo('Pacific/Kiritimati');
    windowIsFocused();
    expect(seen).toEqual(['Asia/Seoul', 'Pacific/Kiritimati']);
    stop();
  });

  it('is the zone of the settings, wherever the browser is, once the reader picked one', async () => {
    const { workspace, backend } = setup();
    await backend.patchSettings({ timeZone: 'Europe/Oslo' });
    await workspace.load();
    browserTravelsTo('Asia/Seoul');
    const seen: string[] = [];
    const stop = watched(() => seen.push(workspace.regional.timeZone));
    browserTravelsTo('America/Lima');
    pageIs('visible');
    expect(seen.at(-1)).toBe('Europe/Oslo');
    stop();
  });
});
