/**
 * Where the app learns the reader's time zone, first day of the week and
 * way of writing hours.
 *
 * This is the only file that asks the browser for its time zone. Everything
 * else takes the time zone as an argument, and gets it from `regional()`.
 *
 * The settings will be part of the reader's account. Until the app talks to
 * a server they are the defaults: follow the browser and the language.
 */
import {
  DEFAULT_REGIONAL_SETTINGS,
  isTimeZone,
  resolveRegional,
  type Regional,
  type RegionalSettings,
} from './logic/regional.ts';

/** The time zone the browser is set to, as an IANA name. */
export function browserTimeZone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone;
}

/** The longest name of a time zone the server takes. */
const MAX_TIME_ZONE_LENGTH = 64;

/** The last name found out to be one the server takes or not, so that a name is looked up once. */
let judged: { zone: string; taken: boolean } | undefined;

function isTakenTimeZone(zone: string): boolean {
  return zone !== '' && zone !== 'auto' && zone.length <= MAX_TIME_ZONE_LENGTH && isTimeZone(zone);
}

/**
 * The device's time zone as the server takes it (an IANA name of at most 64 characters
 * that this runtime knows), or `undefined` where the browser says none such. What is
 * told to the server of the device's zone (`X-Fvoci-Time-Zone`, the settings of who
 * follows the device) is this, never the raw answer.
 */
export function deviceTimeZone(): string | undefined {
  // Asked with every request: a browser that cannot say its zone sends none, and the
  // request goes out all the same.
  try {
    const zone = browserTimeZone().trim();
    if (judged?.zone !== zone) judged = { zone, taken: isTakenTimeZone(zone) };
    return judged.taken ? zone : undefined;
  } catch {
    return undefined;
  }
}

let settings: RegionalSettings = DEFAULT_REGIONAL_SETTINGS;

/** Replaces the settings: called when the reader's account settings arrive or change. */
export function setRegionalSettings(next: RegionalSettings): void {
  settings = next;
}

export function regionalSettings(): RegionalSettings {
  return settings;
}

/** The values to pass on, for a reader who reads the app in `locale`. */
export function regional(locale: string): Regional {
  return resolveRegional(settings, locale, browserTimeZone());
}
