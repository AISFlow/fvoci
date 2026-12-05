/**
 * What this browser keeps for the page: in `localStorage` (`'local'`, across
 * visits) or in `sessionStorage` (`'session'`, for the tab). Either may be
 * missing or refuse (storage turned off, a private window, a full quota, or
 * Safari with cookies blocked, where reading the property itself throws):
 * reading then finds nothing and writing answers that nothing was kept, and
 * the page goes on with what it holds for the visit.
 */
export type StorageArea = 'local' | 'session';

function storageOf(area: StorageArea): Storage | undefined {
  try {
    return area === 'local' ? globalThis.localStorage : globalThis.sessionStorage;
  } catch {
    return undefined;
  }
}

/** The text kept under `key`: null when there is none, or the storage cannot be read. */
export function readStored(key: string, area: StorageArea = 'local'): string | null {
  try {
    return storageOf(area)?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

/** The JSON kept under `key`: undefined when there is none, it is no JSON, or the storage cannot be read. */
export function readStoredJson(key: string, area: StorageArea = 'local'): unknown {
  const text = readStored(key, area);
  if (text === null) return undefined;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return undefined;
  }
}

/** Keeps `value` under `key`, or takes the key away (`null`). False when nothing was kept. */
export function writeStored(
  key: string,
  value: string | null,
  area: StorageArea = 'local',
): boolean {
  const storage = storageOf(area);
  try {
    if (value === null) storage?.removeItem(key);
    else storage?.setItem(key, value);
    return storage !== undefined;
  } catch {
    return false;
  }
}

/** The keys kept: none when the storage cannot be read. */
export function storedKeys(area: StorageArea = 'local'): string[] {
  try {
    return Object.keys(storageOf(area) ?? {});
  } catch {
    return [];
  }
}

/** Takes away every key kept that `drops` says. */
export function forgetStored(drops: (key: string) => boolean, area: StorageArea = 'local'): void {
  for (const key of storedKeys(area)) if (drops(key)) writeStored(key, null, area);
}
