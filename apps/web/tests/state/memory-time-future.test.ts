import { describe, expect, it } from 'vitest';

import { MemoryBackend } from '$lib/state/memory/backend.ts';
import { seedWorld } from '$lib/state/memory/seed.ts';

describe('MemoryTime future-window filtering for running vs completed entries', () => {
  it('excludes a running timer patched into the future from future windows while keeping completed future entries queryable', async () => {
    let clock = 1000;
    const { world, readerId } = seedWorld([]);
    world.now = () => clock;
    const backend = new MemoryBackend(world, readerId);

    const started = await backend.time.startTimeEntry({ kind: 'work', note: 'Active timer' });
    await backend.time.patchTimeEntry(started.entry.id, { startedAt: 5000 });

    const beforeWindow = await backend.time.listTimeEntries({ from: 5000, to: 5999 });
    expect(beforeWindow.entries).toEqual([]);
    expect(beforeWindow.summary.count).toBe(0);
    expect(beforeWindow.summary.totalMs).toBe(0);

    // Completed manual entries in a future window remain queryable.
    const futureCompleted = await backend.time.createTimeEntry({
      kind: 'study',
      startedAt: 5100,
      endedAt: 5600,
      note: 'Planned block',
    });
    const withCompleted = await backend.time.listTimeEntries({ from: 5000, to: 5999 });
    expect(withCompleted.entries.map((entry) => entry.id)).toEqual([futureCompleted.id]);
    expect(withCompleted.summary.count).toBe(1);
    expect(withCompleted.summary.totalMs).toBe(500);

    // Once `now` crosses into the window (`now > from`), the running timer is included with 0 server ms.
    clock = 5200;
    const duringWindow = await backend.time.listTimeEntries({ from: 5000, to: 5999 });
    expect(duringWindow.entries.map((entry) => entry.id)).toEqual([
      futureCompleted.id,
      started.entry.id,
    ]);
    expect(duringWindow.summary.count).toBe(2);
    expect(duringWindow.summary.totalMs).toBe(500);
  });
});
