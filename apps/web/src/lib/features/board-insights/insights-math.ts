/**
 * What the insights of a board count, from its cards and its properties
 * alone: nothing here asks the server, the clock or the device. The moment
 * (`nowMs`), the reader's time zone and the first day of their week are
 * arguments, so a test gives the same answer in every zone, and the words
 * that name what has no name of its own ("No value", a person's name) are
 * given by the caller.
 *
 * A card is done by the board's rule (`doneWhen`), as the quick filters and
 * the server read it; for the share done and the sub-cards, a board without
 * one is read by its status property (`statusPropertyOf`), as its sub-cards'
 * progress is. A board with neither has no "done", and nothing here pretends
 * it has. A card is due on the last day of its due date (the board's
 * `dueDatePropertyId`, else its first date property), and overdue when that
 * day is before the reader's today and it is not done by the board's rule:
 * the quick filter "Overdue" counts the same cards, and on a board without a
 * rule it leaves none out, whatever a status or a checkbox says.
 */
import { weekOf } from '$lib/logic/calendar.ts';
import { isCardCompleted, statusPropertyOf } from '$lib/logic/card-hierarchy.ts';
import { addDays, dateOfInstant, daysOf, type CalendarDate } from '$lib/logic/dates.ts';
import { doneRuleOf, isCardDone } from '$lib/logic/filter-done.ts';
import type { Weekday } from '$lib/logic/regional.ts';
import {
  cardProperty,
  parseDateValue,
  type Card,
  type DoneRule,
  type FilterClause,
  type PropertyTemplate,
} from '$lib/logic/wire.ts';

import { clause, emptyToFilters } from './insights-filter.ts';

/** What the insights read of a board. */
export interface InsightsBoard {
  properties: readonly PropertyTemplate[];
  doneWhen?: DoneRule | null | undefined;
  dueDatePropertyId?: string | null | undefined;
}

/** The moment and the reader's calendar. */
export interface InsightsClock {
  nowMs: number;
  timeZone: string;
  weekStart: Weekday;
}

/** A card as a list has it: its tasks counted where the list says. */
export type InsightsCard = Card & { tasksTotal?: number; tasksDone?: number };

/** The words for what has no name of its own. */
export interface InsightsNames {
  person: (userId: string) => string;
  noValue: string;
  unassigned: string;
  checked: string;
  unchecked: string;
}

/** The key of the part of the cards with no value. */
export const NO_VALUE = '';

/** The kinds of property the cards can be counted by. */
const GROUPABLE = new Set(['select', 'multiSelect', 'checkbox', 'person', 'multiPerson']);
const PEOPLE = new Set(['person', 'multiPerson']);

export const isGroupable = (property: PropertyTemplate): boolean => GROUPABLE.has(property.type);
export const isPeople = (property: PropertyTemplate): boolean => PEOPLE.has(property.type);
/** Whether a card can hold several values of the property, and so count in several parts. */
export const isMultiValued = (property: PropertyTemplate): boolean =>
  property.type === 'multiSelect' || property.type === 'multiPerson';

/**
 * The property the cards are counted by at first: the view's grouping where
 * it is one they can be, else the first select, else the first that can be.
 */
export function defaultGrouping(
  properties: readonly PropertyTemplate[],
  viewGroupBy: string | undefined,
): PropertyTemplate | undefined {
  const groupable = properties.filter(isGroupable);
  return (
    groupable.find((property) => property.id === viewGroupBy) ??
    groupable.find((property) => property.type === 'select') ??
    groupable[0]
  );
}

/** Whether a card is done, where the board says what done is; undefined where it does not. */
export function completionOf(board: InsightsBoard): ((card: Card) => boolean) | undefined {
  const rule = doneRuleOf(board.doneWhen, board.properties);
  if (rule) return (card) => isCardDone(rule, card);
  const status = statusPropertyOf(board.properties);
  if (!status) return undefined;
  return (card) => isCardCompleted(card, board.properties, status);
}

/**
 * Whether a card is done by the board's rule alone, as the quick filters read
 * it (`Overdue`); undefined where the board has none. The deadlines and the
 * count of the overdue read this, so that they count what that filter shows.
 */
export function doneByRuleOf(board: InsightsBoard): ((card: Card) => boolean) | undefined {
  const rule = doneRuleOf(board.doneWhen, board.properties);
  return rule && ((card) => isCardDone(rule, card));
}

/** The board's due date: the property it names, else its first date property. */
export function duePropertyOf(board: InsightsBoard): PropertyTemplate | undefined {
  const dates = board.properties.filter((property) => property.type === 'date');
  return dates.find((property) => property.id === board.dueDatePropertyId) ?? dates[0];
}

/** The day a card is due by a date property: the last day of its value, in the reader's zone. */
export function dueDayOf(
  card: Card,
  propertyId: string,
  timeZone: string,
): CalendarDate | undefined {
  return daysOf(parseDateValue(cardProperty(card, propertyId)), timeZone)?.last;
}

/** The values a card holds of a property, as identifiers; none for an empty one. */
export function valuesOf(card: Card, property: PropertyTemplate): string[] {
  const value = cardProperty(card, property.id);
  if (Array.isArray(value)) {
    return value.filter((one): one is string => typeof one === 'string' && one !== '');
  }
  return typeof value === 'string' && value !== '' ? [value] : [];
}

// ------------------------------------------------------------- distribution

/** One part of the cards: those with one value of the property, or with none. */
export interface Bucket {
  key: string;
  label: string;
  /** A colour token of the theme (`option-blue`, `primary`). */
  color: string;
  cardIds: string[];
  /** The condition that narrows a view to this part, where a filter can say it. */
  filter?: FilterClause | undefined;
}

/** How the cards are spread over the values of one property. */
export interface Distribution {
  property: PropertyTemplate;
  /** A card can count in several parts: the parts then make no whole. */
  multi: boolean;
  /** How many cards were counted; a part's share is of these. */
  total: number;
  buckets: Bucket[];
}

/**
 * The parts of a checkbox: ticked and not, both always shown. A box holds
 * `true` or nothing; where a card holds something else (written by another
 * client), a filter would not part the cards as these parts do, and they
 * offer none.
 */
function checkboxBuckets(
  cards: readonly Card[],
  property: PropertyTemplate,
  names: InsightsNames,
): Bucket[] {
  const ticked: string[] = [];
  const unticked: string[] = [];
  let exact = true;
  for (const card of cards) {
    const isTicked = cardProperty(card, property.id) === 'true';
    (isTicked ? ticked : unticked).push(card.id);
    if (!isTicked && !emptyToFilters(card, property)) exact = false;
  }
  return [
    {
      key: 'true',
      label: names.checked,
      color: 'option-green',
      cardIds: ticked,
      filter: exact ? clause(property.id, 'isSet', []) : undefined,
    },
    {
      key: 'false',
      label: names.unchecked,
      color: 'option-gray',
      cardIds: unticked,
      filter: exact ? clause(property.id, 'isNotSet', []) : undefined,
    },
  ];
}

/**
 * The part of the cards with no value: its filter (`isEmpty`) only where it
 * matches them all. A card that holds only an option deleted since (or
 * anything else that names nothing) has no value here, but is no empty one
 * to a filter, which would then hide it.
 */
function noValueBucket(property: PropertyTemplate, label: string, cards: readonly Card[]): Bucket {
  return {
    key: NO_VALUE,
    label,
    color: 'input-border',
    cardIds: cards.map((card) => card.id),
    filter: cards.every((card) => emptyToFilters(card, property))
      ? clause(property.id, 'isEmpty', [])
      : undefined,
  };
}

/** The parts of a select: one per option in the board's order (empty ones too), then "No value". */
function optionBuckets(
  cards: readonly Card[],
  property: PropertyTemplate,
  names: InsightsNames,
): Bucket[] {
  const known = new Set(property.options.map((option) => option.id));
  const parts = new Map<string, string[]>(property.options.map((option) => [option.id, []]));
  const none: Card[] = [];
  for (const card of cards) {
    const chosen = valuesOf(card, property).filter((id) => known.has(id));
    if (chosen.length === 0) none.push(card);
    for (const id of new Set(chosen)) parts.get(id)?.push(card.id);
  }
  const buckets: Bucket[] = property.options.map((option) => ({
    key: option.id,
    label: option.label,
    color: `option-${option.color}`,
    cardIds: parts.get(option.id) ?? [],
    filter: clause(property.id, 'includes', [option.id]),
  }));
  if (none.length === 0) return buckets;
  return [...buckets, noValueBucket(property, names.noValue, none)];
}

/** The parts of a person property: the people named, most cards first, then "Unassigned". */
function peopleBuckets(
  cards: readonly Card[],
  property: PropertyTemplate,
  names: InsightsNames,
): Bucket[] {
  const parts = new Map<string, string[]>();
  const none: Card[] = [];
  for (const card of cards) {
    const people = new Set(valuesOf(card, property));
    if (people.size === 0) none.push(card);
    for (const id of people) {
      const own = parts.get(id);
      if (own) own.push(card.id);
      else parts.set(id, [card.id]);
    }
  }
  const buckets = [...parts].map(([id, cardIds]) => ({
    key: id,
    label: names.person(id),
    color: 'option-blue',
    cardIds,
    filter: clause(property.id, 'includes', [id]),
  }));
  buckets.sort(
    (one, other) =>
      other.cardIds.length - one.cardIds.length ||
      one.label.localeCompare(other.label) ||
      (one.key < other.key ? -1 : 1),
  );
  if (none.length === 0) return buckets;
  return [...buckets, noValueBucket(property, names.unassigned, none)];
}

/** How `cards` are spread over the values of `property`. */
export function distributionOf(
  cards: readonly Card[],
  property: PropertyTemplate,
  names: InsightsNames,
): Distribution {
  const buckets =
    property.type === 'checkbox'
      ? checkboxBuckets(cards, property, names)
      : isPeople(property)
        ? peopleBuckets(cards, property, names)
        : optionBuckets(cards, property, names);
  return { property, multi: isMultiValued(property), total: cards.length, buckets };
}

// ------------------------------------------------------------------ workload

/** One person's cards, split by the status they are in. */
export interface WorkloadRow {
  key: string;
  label: string;
  cardIds: string[];
  /** The statuses the person's cards are in, in the status property's order; none empty. */
  segments: Bucket[];
  filter?: FilterClause | undefined;
}

/** Who has how many cards, and in which status. */
export interface Workload {
  person: PropertyTemplate;
  status: PropertyTemplate | undefined;
  rows: WorkloadRow[];
}

/** The cards of every person of `person` (and those of nobody), each split by `status`. */
export function workloadOf(
  cards: readonly Card[],
  person: PropertyTemplate,
  status: PropertyTemplate | undefined,
  names: InsightsNames,
): Workload {
  const byId = new Map(cards.map((card) => [card.id, card]));
  const rows = distributionOf(cards, person, names).buckets.map((bucket): WorkloadRow => {
    const own = bucket.cardIds.flatMap((id) => byId.get(id) ?? []);
    const segments = status
      ? distributionOf(own, status, names).buckets.filter((part) => part.cardIds.length > 0)
      : [{ ...bucket, key: 'all', color: 'option-blue', filter: undefined }];
    return { ...bucket, segments, filter: bucket.filter };
  });
  return { person, status, rows };
}

/** The statuses the workload's rows hold, in the status property's order, "No value" last. */
export function workloadStatuses(
  workload: Workload,
): { key: string; label: string; color: string }[] {
  const { status } = workload;
  if (!status) return [];
  const first = new Map<string, Bucket>();
  for (const row of workload.rows) {
    for (const segment of row.segments) {
      if (!first.has(segment.key)) first.set(segment.key, segment);
    }
  }
  const options = new Set(status.options.map((option) => option.id));
  const held = [
    ...status.options.flatMap((option) => first.get(option.id) ?? []),
    ...[...first.values()].filter((segment) => !options.has(segment.key)),
  ];
  return held.map(({ key, label, color }) => ({ key, label, color }));
}

// ------------------------------------------------------------------ deadlines

export const HORIZONS = ['overdue', 'today', 'thisWeek', 'next30', 'later', 'noDate'] as const;
export type HorizonId = (typeof HORIZONS)[number];

/** The token each part of the horizon is drawn in. */
const HORIZON_COLORS: Record<HorizonId, string> = {
  overdue: 'option-red',
  today: 'option-orange',
  thisWeek: 'option-yellow',
  next30: 'option-blue',
  later: 'option-purple',
  noDate: 'input-border',
};

/** When the cards are due, by one date property: every open card in exactly one part. */
export interface Horizon {
  property: PropertyTemplate;
  today: CalendarDate;
  /** In `HORIZONS`' order; `label` is the part's identifier, for the caller to name. */
  buckets: (Bucket & { key: HorizonId })[];
  /** The done cards left out: a deadline met is no longer one. */
  doneLeftOut: number;
}

/** Which part of the horizon a day falls in, seen from `today`. */
export function horizonOf(
  day: CalendarDate | undefined,
  today: CalendarDate,
  weekEnd: CalendarDate,
): HorizonId {
  if (day === undefined) return 'noDate';
  if (day < today) return 'overdue';
  if (day === today) return 'today';
  if (day <= weekEnd) return 'thisWeek';
  return day <= addDays(today, 30) ? 'next30' : 'later';
}

/** The reader's today and the last day of their week, at `clock`. */
export function todayAndWeekEnd(clock: InsightsClock): {
  today: CalendarDate;
  weekEnd: CalendarDate;
} {
  const today = dateOfInstant(clock.nowMs, clock.timeZone);
  return { today, weekEnd: weekOf(today, clock.weekStart)[6] ?? today };
}

/** When the open cards are due by `property`, seen from the reader's today. */
export function horizonFor(
  cards: readonly Card[],
  property: PropertyTemplate,
  done: ((card: Card) => boolean) | undefined,
  clock: InsightsClock,
): Horizon {
  const { today, weekEnd } = todayAndWeekEnd(clock);
  const parts = new Map<HorizonId, string[]>(HORIZONS.map((id) => [id, []]));
  let doneLeftOut = 0;
  for (const card of cards) {
    if (done?.(card)) {
      doneLeftOut += 1;
      continue;
    }
    parts
      .get(horizonOf(dueDayOf(card, property.id, clock.timeZone), today, weekEnd))
      ?.push(card.id);
  }
  const buckets = HORIZONS.map((id) => ({
    key: id,
    label: id,
    color: HORIZON_COLORS[id],
    cardIds: parts.get(id) ?? [],
  }));
  return { property, today, buckets, doneLeftOut };
}

// ----------------------------------------------------------------------- KPIs

/** The headline counts: each only where the board has what it reads. */
export interface Kpis {
  total: number;
  /** Where the board says what done is. */
  completed?: { count: number; ratio: number } | undefined;
  /** Where the board has a due date. */
  overdue?: number | undefined;
  /** Where the board has a person property: the cards its first one names nobody in. */
  unassigned?: number | undefined;
  /** Where some of the cards are sub-cards: how many, and how many done where done is known. */
  subcards?: { total: number; done: number | undefined } | undefined;
  /** Where the cards' bodies hold tasks: how many, and how many ticked. */
  checklist?: { total: number; done: number } | undefined;
}

const ratio = (part: number, whole: number): number => (whole === 0 ? 0 : part / whole);

/** The tasks of the cards' bodies, where any card has some. */
function checklistOf(cards: readonly InsightsCard[]): Kpis['checklist'] {
  let total = 0;
  let done = 0;
  for (const card of cards) {
    total += Math.max(0, card.tasksTotal ?? 0);
    done += Math.max(0, card.tasksDone ?? 0);
  }
  return total > 0 ? { total, done: Math.min(done, total) } : undefined;
}

/**
 * The headline counts of `cards`. `parents` are the identifiers of every
 * card of the board: a card is a sub-card when its parent is one of them.
 */
export function kpisOf(
  cards: readonly InsightsCard[],
  board: InsightsBoard,
  clock: InsightsClock,
  parents: ReadonlySet<string>,
): Kpis {
  const done = completionOf(board);
  const due = duePropertyOf(board);
  const person = board.properties.find(isPeople);
  const doneCount = done ? cards.filter(done).length : 0;
  const subs = cards.filter((card) => card.parentId !== card.id && parents.has(card.parentId));
  const overdue = due
    ? horizonFor(cards, due, doneByRuleOf(board), clock).buckets[0]?.cardIds.length
    : undefined;
  return {
    total: cards.length,
    completed: done ? { count: doneCount, ratio: ratio(doneCount, cards.length) } : undefined,
    overdue,
    unassigned: person
      ? cards.filter((card) => valuesOf(card, person).length === 0).length
      : undefined,
    subcards:
      subs.length > 0
        ? { total: subs.length, done: done ? subs.filter(done).length : undefined }
        : undefined,
    checklist: checklistOf(cards),
  };
}
