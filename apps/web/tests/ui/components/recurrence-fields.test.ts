/**
 * The fields of how a card repeats (components/recurrence/RecurrenceFields): its own
 * rule's fields are offered only where the board lets cards repeat, and the button that
 * clears its last date can be seen to be focused and touched in a sheet.
 */
import { cleanup, render } from '@testing-library/svelte';
import { afterEach, describe, expect, it } from 'vitest';

import RecurrenceFields from '$lib/components/recurrence/RecurrenceFields.svelte';
import type { CalendarDate } from '$lib/logic/dates.ts';
import type { Recurrence } from '$lib/logic/recurrence.ts';

afterEach(() => {
  cleanup();
});

const OWN: Recurrence = {
  every: 3,
  unit: 'day',
  anchor: 'due',
  until: '2027-03-31' as CalendarDate,
};

function show(allowed: boolean) {
  return render(RecurrenceFields, { recurrence: OWN, allowed, onChange: () => undefined });
}

describe('the fields of a rule of its own', () => {
  it('are offered where the board lets its cards repeat', () => {
    const { container } = show(true);
    expect(container.querySelector('[data-slot="recurrence-own"]')).not.toBeNull();
    const clear = container.querySelector('[data-slot="recurrence-until"]')?.nextElementSibling;
    expect(clear?.className).toContain('focus-visible:ring-2');
    expect(clear?.className).toContain('group-data-[presentation=sheet]/surface:size-touch');
  });

  it('are not offered where it does not, though the card repeats so already', () => {
    const { container } = show(false);
    expect(container.querySelector('[data-slot="recurrence-own"]')).toBeNull();
    expect(container.querySelector('[data-slot="recurrence-clear"]')).not.toBeNull();
  });
});
