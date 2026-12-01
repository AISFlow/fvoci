/**
 * The device's time zone, as a value that is read again when it can have changed.
 *
 * A traveller's browser changes its zone while a tab stays open, and the page is told
 * nothing: the zone is known only when it is asked. So it is asked again each time the
 * page is shown after it was hidden and each time its window gets the focus, and what
 * read it in an effect, the template or a `$derived` (`Workspace.regional`, and so the
 * day of `DeviceToday`) is run again if it is another than the one it last read.
 *
 * Not made with `createSubscriber`, the usual way to follow what is outside Svelte: that
 * makes a render effect each time a `$derived` that reads it is worked out, also where
 * nothing observes it (`Workspace.regional` is read by handlers and plain functions too),
 * and such an effect has no owner to end it, so the subscription would never end and
 * would keep what it saw. This makes no effect: its two listeners are the page's, set
 * once, the first time the zone is read, and all they do is compare two names.
 */
import { on } from 'svelte/events';

import { browserTimeZone } from '../regional.ts';

class DeviceTimeZone {
  /** Raised when a look finds the zone another than the one last told: its readers read again. */
  #changes = $state.raw(0);
  /**
   * The zone the readers were last told is the device's: the one of the first read, then
   * the one each change found. Not the one the last read got: a reader may read the zone
   * before any look does (`Workspace.regional`, run again by another setting), and then
   * the others, who read it before the journey, would never be told of it.
   */
  #announced: string | undefined;
  #listening = false;

  get name(): string {
    this.#listen();
    this.#followChanges();
    const zone = browserTimeZone();
    this.#announced ??= zone;
    return zone;
  }

  /** Read for the sake of who reads the zone in an effect or a `$derived`: run again by a change. */
  #followChanges(): number {
    return this.#changes;
  }

  #listen(): void {
    if (this.#listening || typeof document === 'undefined') return;
    this.#listening = true;
    const look = (): void => {
      // Only a change is told: the same zone again would run the readers for nothing.
      const zone = browserTimeZone();
      if (this.#announced !== undefined && zone !== this.#announced) {
        this.#announced = zone;
        this.#changes += 1;
      }
    };
    on(document, 'visibilitychange', () => {
      if (document.visibilityState === 'visible') look();
    });
    on(window, 'focus', look);
  }

  /** Where a test starts as a page does: told nothing yet, for the zone its first read gets. */
  resetForTests(): void {
    this.#announced = undefined;
  }
}

const device = new DeviceTimeZone();

/** The time zone the browser is set to now, an IANA name; followed where it is read in an effect, the template or a `$derived`. */
export function reactiveBrowserTimeZone(): string {
  return device.name;
}

/** For the tests of one page after another in one: the next read is the page's first. */
export function resetDeviceTimeZoneForTests(): void {
  device.resetForTests();
}
