/**
 * What an intake form shows and sends: a question waits for an earlier select
 * or checkbox, a hidden one sends nothing, blanks send nothing, and moving a
 * question takes away a condition that would wait for a later one.
 */
import { expect, test } from 'vitest';

import {
  conditionCandidates,
  isAskedType,
  isBlank,
  movedField,
  shownFields,
  submittedValues,
  type ConditionalField,
} from '$lib/logic/intake-form.ts';

const FIELDS: ConditionalField[] = [
  { propertyId: 'kind', type: 'select' },
  { propertyId: 'steps', type: 'text', showWhen: { propertyId: 'kind', equalsOptionId: 'bug' } },
  { propertyId: 'urgent', type: 'checkbox' },
  { propertyId: 'mail', type: 'email', showWhen: { propertyId: 'urgent', equalsOptionId: 'true' } },
  {
    propertyId: 'calm',
    type: 'text',
    showWhen: { propertyId: 'urgent', equalsOptionId: 'false' },
  },
  { propertyId: 'when', type: 'date' },
  { propertyId: 'tags', type: 'multiSelect' },
];

test('a question is shown while the earlier one it waits for has its answer', () => {
  expect([...shownFields(FIELDS, {})]).toEqual(['kind', 'urgent', 'calm', 'when', 'tags']);
  expect([...shownFields(FIELDS, { kind: 'bug', urgent: 'true' })]).toEqual([
    'kind',
    'steps',
    'urgent',
    'mail',
    'when',
    'tags',
  ]);
});

test('a condition on a later or hidden question shows nothing', () => {
  const later: ConditionalField[] = [
    { propertyId: 'steps', type: 'text', showWhen: { propertyId: 'kind', equalsOptionId: 'bug' } },
    { propertyId: 'kind', type: 'select' },
  ];
  expect([...shownFields(later, { kind: 'bug' })]).toEqual(['kind']);
  const chained: ConditionalField[] = [
    { propertyId: 'kind', type: 'select' },
    {
      propertyId: 'urgent',
      type: 'checkbox',
      showWhen: { propertyId: 'kind', equalsOptionId: 'bug' },
    },
    {
      propertyId: 'mail',
      type: 'email',
      showWhen: { propertyId: 'urgent', equalsOptionId: 'true' },
    },
  ];
  expect([...shownFields(chained, { kind: 'idea', urgent: 'true' })]).toEqual(['kind']);
});

test('only what is shown and says something is sent, as a card keeps it', () => {
  const values = submittedValues(FIELDS, {
    kind: 'idea',
    steps: 'hidden now',
    urgent: 'false',
    calm: '  fine  ',
    when: '2026-12-04',
    tags: ['x', 'x', 'y'],
  });
  expect(values).toEqual({
    kind: 'idea',
    calm: '  fine  ',
    when: { from: '2026-12-04' },
    tags: ['x', 'y'],
  });
});

test('blanks say nothing', () => {
  expect(isBlank('text', '   ')).toBe(true);
  expect(isBlank('checkbox', 'false')).toBe(true);
  expect(isBlank('multiSelect', [])).toBe(true);
  expect(isBlank('select', 'bug')).toBe(false);
  expect(isAskedType('person')).toBe(false);
  expect(isAskedType('phone')).toBe(true);
});

test('a question waits only for an earlier select or checkbox', () => {
  expect(conditionCandidates(FIELDS, 4).map((field) => field.propertyId)).toEqual([
    'kind',
    'urgent',
  ]);
  expect(conditionCandidates(FIELDS, 0)).toEqual([]);
});

test('moving a question above the one it waits for takes its condition away', () => {
  const moved = movedField(FIELDS, 1, 0);
  expect(moved.map((field) => field.propertyId).slice(0, 2)).toEqual(['steps', 'kind']);
  expect(moved[0]?.showWhen).toBeUndefined();
  expect(moved[3]?.showWhen).toEqual({ propertyId: 'urgent', equalsOptionId: 'true' });
});
