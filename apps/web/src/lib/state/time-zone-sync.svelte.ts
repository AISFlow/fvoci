/**
 * The time zone of who leaves it to follow the device ("Automatic").
 *
 * The server reckons the reader's days (a course's today and overdue, the hub
 * of today, the reminders) in `UserSettings.timeZone`, and in UTC while that
 * is `"auto"`. So the zone a reader follows the device for is the device's,
 * told to the server, and the choice itself is kept apart, in the state the
 * client keeps with the account (`FOLLOWS_DEVICE`): the settings show
 * "Automatic" still, and a device in another zone tells its own once it is
 * entered, and again while the page is open each time the device is found in another
 * (`followDeviceTimeZone`). A zone picked by hand is kept as it is, wherever the reader is.
 */
import { SvelteMap } from 'svelte/reactivity';

import { deviceTimeZone, setRegionalSettings } from '../regional.ts';

import { reactiveBrowserTimeZone } from './device-time-zone.svelte.ts';
import type { Workspace } from './workspace.svelte.ts';

/** The entry of the client's state that says the reader follows the device's time zone. */
export const FOLLOWS_DEVICE = 'timeZoneFollowsDevice';

/** Upper bound on consecutive auto-sync retries when the device zone keeps mutating mid-flight. */
const MAX_SYNC_ROUNDS = 5;

/**
 * Whether the reader follows the device, as last read or chosen here, for each workspace (one for
 * the app). Made as the module loads, outside anything that reads it: state made while a derived
 * or a template runs is not a dependency of that run.
 */
const follows = new SvelteMap<Workspace, boolean>();

interface ManualBaseline {
  timeZone: string;
  follows: boolean | undefined;
  hasTold: boolean;
  told: string | undefined;
}

interface SyncRecord {
  /** Whether `told` holds a zone already checked for this `Workspace`. */
  hasTold: boolean;
  /**
   * The device's zone last settled for this `Workspace` (undefined: the device said none):
   * the same zone is told once, so what another device tells meanwhile is not told back.
   */
  told: string | undefined;
  /** In-flight serialized auto-sync loop, if one is running. */
  running: Promise<boolean> | undefined;
  /** Another `syncDeviceTimeZone` trigger arrived while `running` was in flight. */
  rerun: boolean;
  /** Incremented on every manual `chooseTimeZone` so stale auto-sync responses are discarded. */
  manualGen: number;
  /** Whether `FOLLOWS_DEVICE` is currently persisted in `screenState` on the server. */
  persistedFollows: boolean | 'unknown';
  /** Number of unfinished `chooseTimeZone` calls on this `Workspace`. */
  manualActive: number;
  /** Tail of serialized manual `chooseTimeZone` writes on this `Workspace`. */
  manualChain: Promise<void> | undefined;
  /** Last server-settled state before unfinished manual choices began. */
  baseline: ManualBaseline | undefined;
  /** Latest optimistic timezone requested by an unfinished `chooseTimeZone` call. */
  optimisticZone: string | undefined;
}

const records = new WeakMap<Workspace, SyncRecord>();

function recordOf(workspace: Workspace): SyncRecord {
  let rec = records.get(workspace);
  if (!rec) {
    rec = {
      hasTold: false,
      told: undefined,
      running: undefined,
      rerun: false,
      manualGen: 0,
      persistedFollows: 'unknown',
      manualActive: 0,
      manualChain: undefined,
      baseline: undefined,
      optimisticZone: undefined,
    };
    records.set(workspace, rec);
    if ('onClose' in workspace && typeof workspace.onClose === 'function') {
      workspace.onClose(() => {
        follows.delete(workspace);
        records.delete(workspace);
      });
    }
  }
  return rec;
}

/** Whether the reader follows the device's time zone: chosen so, or never set. */
export function followsDeviceTimeZone(workspace: Workspace): boolean {
  return follows.get(workspace) === true || workspace.settings.timeZone === 'auto';
}

async function syncOnce(
  workspace: Workspace,
  rec: SyncRecord,
  zone: string | undefined,
): Promise<boolean> {
  if (!workspace.me?.id || (rec.hasTold && rec.told === zone)) return false;
  const gen = rec.manualGen;
  const { backend } = workspace;
  try {
    const unset = workspace.settings.timeZone === 'auto';
    // Known once read or chosen; the state kept with the account is read for the first time only.
    let following = follows.get(workspace);
    if (following === undefined) {
      const persisted = (await backend.screenState())[FOLLOWS_DEVICE] === '1';
      if (rec.manualGen !== gen) return false;
      rec.persistedFollows = persisted;
      following = unset || persisted;
    } else if (unset) {
      following = true;
    }
    follows.set(workspace, following);
    if (!following || zone === undefined || zone === workspace.settings.timeZone) {
      rec.hasTold = true;
      rec.told = zone;
      return false;
    }
    const settingsZoneBefore = workspace.settings.timeZone;
    const saved = await backend.patchSettings({ timeZone: zone });
    if (
      rec.manualGen !== gen ||
      (workspace.settings.timeZone !== settingsZoneBefore &&
        workspace.settings.timeZone !== saved.timeZone)
    ) {
      return false;
    }
    if (unset) {
      await backend.patchScreenState({ [FOLLOWS_DEVICE]: '1' });
      rec.persistedFollows = true;
      if (rec.manualGen !== gen) return false;
    }
    workspace.settings = saved;
    setRegionalSettings(saved);
    rec.hasTold = true;
    rec.told = zone;
    return true;
  } catch {
    // Non-fatal: e.g. a read-only backend; the settings stay as they are, quietly.
    if (rec.manualGen === gen) {
      rec.hasTold = true;
      rec.told = zone;
    }
    return false;
  }
}

/**
 * Tells the server the device's zone where the reader follows it (chosen so,
 * or never set: then the choice is kept), once for each zone of the device
 * for each `Workspace`. Serializes concurrent auto-sync writes and re-checks
 * the latest device zone against stored settings after each write settles.
 */
export function syncDeviceTimeZone(workspace: Workspace): Promise<boolean> {
  const rec = recordOf(workspace);
  if (rec.running) {
    rec.rerun = true;
    return rec.running;
  }
  const zone = deviceTimeZone();
  if (!workspace.me?.id || (rec.hasTold && rec.told === zone)) {
    return Promise.resolve(false);
  }
  const shouldRerun = (): boolean => rec.rerun;
  const run = (async (): Promise<boolean> => {
    let anyChanged = false;
    try {
      for (let round = 0; round < MAX_SYNC_ROUNDS; round += 1) {
        rec.rerun = false;
        const inspected = deviceTimeZone();
        if (await syncOnce(workspace, rec, inspected)) anyChanged = true;
        const latest = deviceTimeZone();
        const bounced =
          follows.get(workspace) === true &&
          latest !== undefined &&
          latest !== inspected &&
          latest !== workspace.settings.timeZone;
        if (!shouldRerun() && !bounced) break;
      }
      return anyChanged;
    } finally {
      rec.running = undefined;
      rec.rerun = false;
    }
  })();
  rec.running = run;
  return run;
}

/**
 * While the component that calls it is shown, tells the server the device's zone as soon as the
 * workspace is ready and again each time the device is found in another (the page shown or
 * focused after the browser's zone changed): for who follows the device, the zone kept
 * (`UserSettings.timeZone`, which the server reckons the reader's days in) follows the traveller.
 * Call it while a component is set up, with the workspace as the component has it now.
 */
export function followDeviceTimeZone(workspace: () => Workspace): void {
  $effect(() => {
    // Read for the sake of this effect: it runs again where the device's zone is another.
    reactiveBrowserTimeZone();
    const current = workspace();
    if (current.entered === 'ready' && current.me) void syncDeviceTimeZone(current);
  });
}

async function persistManualFollows(
  workspace: Workspace,
  rec: SyncRecord,
  gen: number,
  following: boolean,
): Promise<void> {
  try {
    if (following) {
      await workspace.backend.patchScreenState({ [FOLLOWS_DEVICE]: '1' });
      rec.persistedFollows = true;
      return;
    }
    if (rec.persistedFollows === true) {
      await workspace.backend.patchScreenState({}, [FOLLOWS_DEVICE]);
      rec.persistedFollows = false;
      return;
    }
    if (rec.persistedFollows === 'unknown') {
      const state = await workspace.backend.screenState();
      if (state[FOLLOWS_DEVICE] === '1') {
        if (rec.manualGen === gen) {
          await workspace.backend.patchScreenState({}, [FOLLOWS_DEVICE]);
          rec.persistedFollows = false;
        } else {
          rec.persistedFollows = true;
        }
      } else {
        rec.persistedFollows = false;
      }
    }
  } catch (error) {
    workspace.report('save', error);
  }
}

async function rollbackManualChoice(
  workspace: Workspace,
  rec: SyncRecord,
  gen: number,
): Promise<void> {
  const base = rec.baseline;
  const wasFollowing =
    base !== undefined
      ? base.follows === true || base.timeZone === 'auto'
      : followsDeviceTimeZone(workspace);
  if (base?.follows === undefined) follows.delete(workspace);
  else follows.set(workspace, base.follows);
  if (base) {
    rec.hasTold = base.hasTold;
    rec.told = base.told;
  }
  if (wasFollowing) {
    if (base?.follows === true) {
      await persistManualFollows(workspace, rec, gen, true);
    }
    if (rec.manualGen === gen) {
      void syncDeviceTimeZone(workspace);
    }
  } else if (base?.follows === false) {
    await persistManualFollows(workspace, rec, gen, false);
  } else if (rec.manualGen === gen && workspace.entered === 'ready') {
    void syncDeviceTimeZone(workspace);
  }
}

/**
 * The reader picks a time zone: `'auto'` follows the device (its zone is told
 * to the server), another is kept as it is. Shown at once; serialized behind
 * any in-flight auto-sync so an older auto-sync PATCH never lands after the
 * manual choice; a change refused goes back and re-syncs if still following.
 */
export async function chooseTimeZone(workspace: Workspace, timeZone: string): Promise<void> {
  const rec = recordOf(workspace);
  const gen = ++rec.manualGen;
  if (rec.manualActive === 0) {
    rec.baseline = {
      timeZone: workspace.settings.timeZone,
      follows: follows.get(workspace),
      hasTold: rec.hasTold,
      told: rec.told,
    };
  }
  rec.manualActive += 1;

  const following = timeZone === 'auto';
  const device = deviceTimeZone();
  const wanted = following ? (device ?? 'auto') : timeZone;
  follows.set(workspace, following);
  if (following) {
    rec.hasTold = true;
    rec.told = device;
  }
  rec.optimisticZone = wanted;
  const optimistic = { ...workspace.settings, timeZone: wanted };
  workspace.settings = optimistic;
  setRegionalSettings(optimistic);

  const prevManual = rec.manualChain;
  const step = (async (): Promise<void> => {
    if (prevManual) await prevManual;
    if (rec.running) await rec.running;
    if (rec.manualGen !== gen) return;

    const priorZone = rec.baseline?.timeZone ?? workspace.settings.timeZone;
    const rollbackBase = { ...workspace.settings, timeZone: priorZone };
    workspace.settings = rollbackBase;
    await workspace.changeSettings({ timeZone: wanted });

    const failed = workspace.settings === rollbackBase || workspace.settings.timeZone !== wanted;
    if (!failed && rec.baseline) {
      rec.baseline = {
        timeZone: workspace.settings.timeZone,
        follows: following,
        hasTold: rec.hasTold,
        told: rec.told,
      };
    }
    if (rec.manualGen !== gen) {
      if (rec.optimisticZone !== undefined) {
        const nextOptimistic = { ...workspace.settings, timeZone: rec.optimisticZone };
        workspace.settings = nextOptimistic;
        setRegionalSettings(nextOptimistic);
      }
      return;
    }
    if (failed) {
      await rollbackManualChoice(workspace, rec, gen);
      return;
    }
    await persistManualFollows(workspace, rec, gen, following);
  })();

  rec.manualChain = step;
  try {
    await step;
  } finally {
    rec.manualActive -= 1;
    if (rec.manualActive === 0) {
      rec.baseline = undefined;
      rec.optimisticZone = undefined;
      rec.manualChain = undefined;
    }
  }
}
