/**
 * A board for the insights' tests: a status (one of its options, "In review",
 * held by no card), tags, an owner and helpers, a due date, hours and a flag,
 * and the cards to count on it.
 */
import type {
  InsightsBoard,
  InsightsCard,
  InsightsNames,
} from '$lib/features/board-insights/insights-math.ts';
import {
  createCard,
  setCardProperty,
  type PropertyTemplate,
  type PropertyValue,
} from '$lib/logic/wire.ts';

export const STATUS: PropertyTemplate = {
  id: 'status',
  name: 'Status',
  type: 'select',
  options: [
    { id: 'planned', label: 'Planned', color: 'gray' },
    { id: 'doing', label: 'In progress', color: 'blue' },
    { id: 'review', label: 'In review', color: 'purple' },
    { id: 'blocked', label: 'Blocked', color: 'red' },
    { id: 'done', label: 'Done', color: 'green' },
  ],
};
export const TAGS: PropertyTemplate = {
  id: 'tags',
  name: 'Tags',
  type: 'multiSelect',
  options: [
    { id: 'ui', label: 'UI', color: 'purple' },
    { id: 'api', label: 'API', color: 'orange' },
  ],
};
export const OWNER: PropertyTemplate = { id: 'owner', name: 'Owner', type: 'person', options: [] };
export const HELPERS: PropertyTemplate = {
  id: 'helpers',
  name: 'Helpers',
  type: 'multiPerson',
  options: [],
};
export const DUE: PropertyTemplate = { id: 'due', name: 'Due', type: 'date', options: [] };
export const START: PropertyTemplate = { id: 'start', name: 'Start', type: 'date', options: [] };
export const HOURS: PropertyTemplate = { id: 'hours', name: 'Hours', type: 'number', options: [] };
export const FLAG: PropertyTemplate = { id: 'flag', name: 'Flag', type: 'checkbox', options: [] };

export const PROPERTIES = [STATUS, TAGS, OWNER, HELPERS, START, DUE, HOURS, FLAG];

/** The board, its rule of done the status "Done", its due date "Due". */
export const BOARD: InsightsBoard = {
  properties: PROPERTIES,
  doneWhen: { kind: 'option', propertyId: 'status', optionIds: ['done'] },
  dueDatePropertyId: 'due',
};

export const NAMES: InsightsNames = {
  person: (id) => ({ ada: 'Ada', grace: 'Grace', linus: 'Linus' })[id] ?? `?${id}`,
  noValue: 'No value',
  unassigned: 'Unassigned',
  checked: 'Checked',
  unchecked: 'Not checked',
};

/** A card with the values given, and the task counts a list gives it. */
export function card(
  id: string,
  properties: Record<string, PropertyValue> = {},
  extra: { parentId?: string; tasksTotal?: number; tasksDone?: number } = {},
): InsightsCard {
  const made: InsightsCard = createCard({
    id,
    containerId: 'board',
    parentId: extra.parentId ?? '',
    type: 'card',
    title: id,
    fields: {},
    createdAt: 0,
    updatedAt: 0,
    createdBy: '',
    modifiedBy: '',
  });
  for (const [key, value] of Object.entries(properties)) setCardProperty(made, key, value);
  if (extra.tasksTotal !== undefined) made.tasksTotal = extra.tasksTotal;
  if (extra.tasksDone !== undefined) made.tasksDone = extra.tasksDone;
  return made;
}

/** Six cards: one done, the rest open, with owners, tags, dates and hours of all kinds. */
export function sixCards(): InsightsCard[] {
  return [
    card('a', {
      status: 'done',
      owner: 'ada',
      tags: ['ui'],
      due: { from: '2026-12-03' },
      hours: '12',
    }),
    card('b', {
      status: 'doing',
      owner: 'ada',
      tags: ['ui', 'api'],
      helpers: ['grace', 'linus'],
      due: { from: '2026-12-04', to: '2026-12-10' },
      hours: '30',
      flag: 'true',
    }),
    card('c', { status: 'planned', owner: 'grace', due: { from: '2026-12-16' }, hours: '80' }),
    card('d', { status: 'planned', helpers: ['grace'], due: { from: '2026-12-20' }, hours: 'n/a' }),
    card(
      'e',
      { status: 'blocked', owner: 'grace', due: { from: '2027-01-05' } },
      { parentId: 'c' },
    ),
    card('f', { tags: ['api'], hours: '4' }, { parentId: 'a', tasksTotal: 4, tasksDone: 1 }),
  ];
}
