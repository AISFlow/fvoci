/**
 * The form of a time entry (`TimeEntryForm.svelte`) saves the length it shows:
 * an entry kept by the timer has its seconds, and a chip or a typed duration
 * on it, or a typed length in seconds, is saved to the millisecond; a new entry
 * on another day starts at 09:00 on that day's clocks, a day of 23 or 25 hours
 * included. Run under each zone of `tools/test-zones.ts`, and with each of them
 * (and a zone with summer time) as the reader's.
 */
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import TimeEntryForm from '$lib/features/time/TimeEntryForm.svelte';
import type { CalendarDate } from '$lib/logic/dates.ts';
import { fromDateTimeInput, toDateTimeInput } from '$lib/logic/time.ts';
import type { CreateTimeEntryRequest, TimeEntry, TimeEntryPatch } from '$lib/state/time-types.ts';

afterEach(() => {
  vi.useRealTimers();
  cleanup();
});

const ZONES = ['UTC', 'Asia/Seoul', 'Pacific/Kiritimati'] as const;

function entryOf(startedAt: number, endedAt: number | null): TimeEntry {
  return {
    id: 'entry-1',
    workspaceId: null,
    containerId: null,
    blockId: null,
    targetKind: null,
    targetTitle: null,
    kind: 'study',
    startedAt,
    endedAt,
    note: '',
    createdAt: startedAt,
    updatedAt: startedAt,
  };
}

function renderForm(props: {
  mode: 'create' | 'edit';
  timeZone: string;
  entry?: TimeEntry;
  defaultDate?: CalendarDate;
}) {
  const created: CreateTimeEntryRequest[] = [];
  const patched: TimeEntryPatch[] = [];
  const saved: true[] = [];
  render(TimeEntryForm, {
    ...props,
    onCreate: (request: CreateTimeEntryRequest) => {
      created.push(request);
      return Promise.resolve();
    },
    onPatch: (_id: string, patch: TimeEntryPatch) => {
      patched.push(patch);
      return Promise.resolve();
    },
    onCancel: () => undefined,
    onSaved: () => {
      saved.push(true);
    },
  });
  return { created, patched, saved };
}

async function submit(): Promise<void> {
  await fireEvent.click(screen.getByTestId('time-form-submit'));
  await Promise.resolve();
}

describe.each(ZONES)('the time entry form with the reader in %s', (zone) => {
  it('saves exactly an hour when the 1h chip is pressed on an entry the timer kept, seconds and all', async () => {
    // 12:00:45 to 12:20:10 on the reader's clocks.
    const start = (fromDateTimeInput('2026-11-24T12:00', zone) ?? 0) + 45_000;
    const end = (fromDateTimeInput('2026-11-24T12:20', zone) ?? 0) + 10_000;
    const { patched } = renderForm({ mode: 'edit', timeZone: zone, entry: entryOf(start, end) });

    await fireEvent.click(screen.getByTestId('time-chip-60m'));
    expect(screen.getByTestId<HTMLInputElement>('time-form-duration').value).toBe('1h');
    await submit();

    expect(screen.getByTestId('time-form-error').textContent.trim()).toBe('');
    expect(patched).toHaveLength(1);
    expect(patched[0]?.startedAt).toBeUndefined();
    expect(patched[0]?.endedAt).toBe(start + 3_600_000);
  });

  it('adds +15m to the length an entry the timer kept has, to the second', async () => {
    const start = (fromDateTimeInput('2026-11-24T12:00', zone) ?? 0) + 45_000;
    const end = (fromDateTimeInput('2026-11-24T12:20', zone) ?? 0) + 10_000;
    const { patched } = renderForm({ mode: 'edit', timeZone: zone, entry: entryOf(start, end) });

    await fireEvent.click(screen.getByTestId('time-chip-plus-15m'));
    // 19m25s and 15m more.
    expect(screen.getByTestId<HTMLInputElement>('time-form-duration').value).toBe('34m 25s');
    await submit();
    expect(patched[0]?.endedAt).toBe(end + 15 * 60_000);
  });

  it('saves a typed length in seconds as typed, on a new entry of today', async () => {
    vi.useFakeTimers({ toFake: ['Date'], now: Date.UTC(2026, 10, 24, 5, 0, 45) });
    const { created } = renderForm({ mode: 'create', timeZone: zone });
    const duration = screen.getByTestId<HTMLInputElement>('time-form-duration');

    await fireEvent.input(duration, { target: { value: '1분 30초' } });
    await submit();
    expect(created).toHaveLength(1);
    const [request] = created;
    if (!request) throw new Error('nothing was created');
    expect(request.endedAt - request.startedAt).toBe(90_000);
    // The end is now to the minute, as the field shows it.
    expect(request.endedAt).toBe(Date.UTC(2026, 10, 24, 5, 0, 0));
  });

  it('saves 30s on a new entry of another day, from its 09:00', async () => {
    vi.useFakeTimers({ toFake: ['Date'], now: Date.UTC(2026, 10, 24, 5, 0, 45) });
    const { created } = renderForm({
      mode: 'create',
      timeZone: zone,
      defaultDate: '2026-11-20' as CalendarDate,
    });
    const duration = screen.getByTestId<HTMLInputElement>('time-form-duration');
    await fireEvent.input(duration, { target: { value: '30s' } });
    await submit();
    const [request] = created;
    if (!request) throw new Error('nothing was created');
    expect(toDateTimeInput(request.startedAt, zone)).toBe('2026-11-20T09:00');
    expect(request.endedAt - request.startedAt).toBe(30_000);
  });

  it('saves an untouched new entry as its fields show it, to the minute', async () => {
    vi.useFakeTimers({ toFake: ['Date'], now: Date.UTC(2026, 10, 24, 5, 0, 45) });
    const { created } = renderForm({ mode: 'create', timeZone: zone });
    await submit();
    const [request] = created;
    if (!request) throw new Error('nothing was created');
    expect(request.endedAt).toBe(Date.UTC(2026, 10, 24, 5, 0, 0));
    expect(request.endedAt - request.startedAt).toBe(30 * 60_000);
  });

  it('adds +15m to an entry of a whole day: the cap is on typing, not on the chips', async () => {
    const start = fromDateTimeInput('2026-11-23T08:00', zone) ?? 0;
    const end = start + 24 * 3_600_000;
    const { patched } = renderForm({ mode: 'edit', timeZone: zone, entry: entryOf(start, end) });

    await fireEvent.click(screen.getByTestId('time-chip-plus-15m'));
    expect(screen.getByTestId<HTMLInputElement>('time-form-duration').value).toBe('24h 15m');
    await submit();
    expect(screen.getByTestId('time-form-error').textContent.trim()).toBe('');
    expect(patched[0]?.endedAt).toBe(end + 15 * 60_000);
  });

  it('refuses an end that is not a time on a running entry, rather than keeping it running', async () => {
    const start = fromDateTimeInput('2026-11-24T12:00', zone) ?? 0;
    const { patched, saved } = renderForm({
      mode: 'edit',
      timeZone: zone,
      entry: entryOf(start, null),
    });
    const endField = screen.getByTestId<HTMLInputElement>('time-form-ended-at');
    await fireEvent.input(endField, { target: { value: '1969-12-31T12:00' } });
    expect(endField.value).toBe('1969-12-31T12:00');
    await submit();
    expect(screen.getByTestId('time-form-error').textContent.trim()).not.toBe('');
    expect(patched).toHaveLength(0);
    expect(saved).toHaveLength(0);

    // Emptied, the entry stays running, as before.
    await fireEvent.input(endField, { target: { value: '' } });
    await submit();
    expect(saved).toHaveLength(1);
    expect(patched).toHaveLength(0);
  });

  it('refuses a bare number of more hours than a day, and saves nothing', async () => {
    const { created } = renderForm({ mode: 'create', timeZone: zone });
    await fireEvent.input(screen.getByTestId('time-form-duration'), { target: { value: '45' } });
    await submit();
    expect(created).toHaveLength(0);
    expect(screen.getByTestId('time-form-error').textContent).toContain('24');
  });
});

describe('the time entry form on a day the clocks change', () => {
  it.each([
    ['2026-03-08', 'spring forward'],
    ['2026-11-01', 'fall back'],
  ])('starts a new entry of %s (%s) at 09:00 on that day’s clocks', async (day) => {
    vi.useFakeTimers({ toFake: ['Date'], now: Date.UTC(2026, 10, 24, 15, 0, 0) });
    const zone = 'America/New_York';
    const { created } = renderForm({
      mode: 'create',
      timeZone: zone,
      defaultDate: day as CalendarDate,
    });
    expect(screen.getByTestId<HTMLInputElement>('time-form-started-at').value).toBe(`${day}T09:00`);
    expect(screen.getByTestId<HTMLInputElement>('time-form-ended-at').value).toBe(`${day}T09:30`);
    await submit();
    const [request] = created;
    if (!request) throw new Error('nothing was created');
    expect(toDateTimeInput(request.startedAt, zone)).toBe(`${day}T09:00`);
    expect(request.endedAt - request.startedAt).toBe(30 * 60_000);
  });
});
