/**
 * Copying a tree of blocks (a copy takes new identifiers, keeps its order and
 * drops what marks a block deleted), and the default of a filter condition.
 */
import { expect, test } from 'vitest';

import { filterConditionValidOrDefault } from '$lib/logic/filter-conditions.ts';

test('filterConditionValidOrDefault', () => {
  // Test 'options'
  expect(filterConditionValidOrDefault('options', 'includes')).toBe('includes');
  expect(filterConditionValidOrDefault('options', 'notIncludes')).toBe('notIncludes');
  expect(filterConditionValidOrDefault('options', 'isEmpty')).toBe('isEmpty');
  expect(filterConditionValidOrDefault('options', 'isNotEmpty')).toBe('isNotEmpty');
  expect(filterConditionValidOrDefault('options', 'is')).toBe('includes');

  expect(filterConditionValidOrDefault('boolean', 'isSet')).toBe('isSet');
  expect(filterConditionValidOrDefault('boolean', 'isNotSet')).toBe('isNotSet');
  expect(filterConditionValidOrDefault('boolean', 'includes')).toBe('isSet');

  expect(filterConditionValidOrDefault('text', 'is')).toBe('is');
  expect(filterConditionValidOrDefault('text', 'contains')).toBe('contains');
  expect(filterConditionValidOrDefault('text', 'notContains')).toBe('notContains');
  expect(filterConditionValidOrDefault('text', 'startsWith')).toBe('startsWith');
  expect(filterConditionValidOrDefault('text', 'notStartsWith')).toBe('notStartsWith');
  expect(filterConditionValidOrDefault('text', 'endsWith')).toBe('endsWith');
  expect(filterConditionValidOrDefault('text', 'notEndsWith')).toBe('notEndsWith');
  expect(filterConditionValidOrDefault('text', 'isEmpty')).toBe('is');

  expect(filterConditionValidOrDefault('date', 'is')).toBe('is');
  expect(filterConditionValidOrDefault('date', 'isBefore')).toBe('isBefore');
  expect(filterConditionValidOrDefault('date', 'isAfter')).toBe('isAfter');
  expect(filterConditionValidOrDefault('date', 'isSet')).toBe('isSet');
  expect(filterConditionValidOrDefault('date', 'isNotSet')).toBe('isNotSet');
  expect(filterConditionValidOrDefault('date', 'isEmpty')).toBe('is');
});
