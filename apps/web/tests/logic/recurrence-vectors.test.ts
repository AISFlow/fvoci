/**
 * The shared test vectors of `contracts/recurrence-vectors.json`: the next due date of
 * each case is the one the case says, as the server's `Recurrence::next_due` gives it
 * too (`crates/model/tests/recurrence_vectors.rs`).
 */
import { readFileSync } from 'node:fs';
import path from 'node:path';

import { describe, expect, it } from 'vitest';

import { nextDueValue } from '$lib/logic/recurrence-dates.ts';
import { readRecurrence } from '$lib/logic/recurrence.ts';
import type { PropertyValue } from '$lib/logic/wire.ts';

interface Case {
  name: string;
  recurrence: unknown;
  due: PropertyValue | null;
  today: string;
  next: unknown;
}

const CONTRACTS = path.resolve(import.meta.dirname, '../../../../contracts');
const vectors = JSON.parse(
  readFileSync(path.join(CONTRACTS, 'recurrence-vectors.json'), 'utf8'),
) as { cases: Case[] };

describe('the next due date of the shared vectors', () => {
  it('finds the vectors', () => {
    expect(vectors.cases.length).toBeGreaterThanOrEqual(42);
  });

  it.each(vectors.cases)('$name', (one) => {
    const recurrence = readRecurrence(one.recurrence);
    expect(recurrence).toBeDefined();
    if (!recurrence) return;
    const noon = Date.parse(`${one.today}T12:00:00Z`);
    expect(nextDueValue(recurrence, one.due ?? undefined, noon, 'UTC')).toEqual(one.next);
  });
});
