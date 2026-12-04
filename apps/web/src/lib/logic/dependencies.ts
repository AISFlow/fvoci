/**
 * The cards of a board as a graph, by one card relation property.
 *
 * A relation value is written on the card that has it and names other cards
 * with a dependency kind (`fs`, `ss`, `ff`, `sf`) and lag in whole calendar
 * days (`lagDays`). Read as "comes after" (a Gantt chart's predecessors), a
 * card B whose value names A gives the edge A → B: A comes first, B after it.
 *
 * - Identifiers of cards that are not there (deleted) are cut: they give no
 *   edge. They stay in the stored value; see `cutIds`.
 * - A card naming itself, or naming a card twice, gives no edge (twice: one).
 * - Loops are not refused by the server and may already be there. The editor
 *   refuses to close a new one where it is told to (`cardsClosingLoop`);
 *   one that is there is only shown (`edgesOnLoops`). Loop detection ignores
 *   relation kind and lag.
 * - Dates out of order (same day is in order; undated cards are never late):
 *   - `fs`: `startB < endA + lagDays`
 *   - `ss`: `startB < startA + lagDays`
 *   - `ff`: `endB < endA + lagDays`
 *   - `sf`: `endB < startA + lagDays`
 *
 * Everything here is pure: cards in, answers out.
 */
import { addDays, calendarDate, daysBetween, type CalendarDate } from './dates.ts';
import { propertyBehavior } from './properties.ts';
import {
  cardProperties,
  cardProperty,
  isRelationLinksValue,
  parseRelationValue,
  RELATION_LIMIT,
  relationCardIds,
  type Card,
  type PropertyTemplate,
  type PropertyValue,
  type RelationKind,
} from './wire.ts';

/** `from` is named in the relation value of `to`, with its dependency kind and lag days. */
export interface RelationEdge {
  from: string;
  to: string;
  kind: RelationKind;
  lagDays: number;
}

/**
 * The property values a copy of `card` on its own board is made with: a
 * relation names the cards of `cardIds` it named, each once, preserving `kind`
 * and `lagDays`, not `card` itself, at most RELATION_LIMIT. `cardIds` are the
 * cards a copy may name, those in the board's trash too: the caller knows
 * which those are. Stale relation link arrays on properties that are no longer
 * relations are omitted so the copy is accepted by the server; other values
 * are kept as they are.
 */
export function valuesOfCopy(
  card: Card,
  templates: readonly PropertyTemplate[],
  cardIds: ReadonlySet<string>,
): Record<string, PropertyValue> {
  const relationIds = new Set(
    templates.filter((template) => template.type === 'relation').map((template) => template.id),
  );
  const values: Record<string, PropertyValue> = {};
  for (const [id, value] of Object.entries(cardProperties(card))) {
    if (relationIds.has(id)) {
      values[id] = parseRelationValue(value)
        .filter((link) => link.card !== card.id && cardIds.has(link.card))
        .slice(0, RELATION_LIMIT);
    } else if (!isRelationLinksValue(value)) {
      values[id] = value;
    }
  }
  return values;
}

/** The identifiers in a card's value that name no card in `cardIds` (deleted ones). */
export function cutIds(card: Card, propertyId: string, cardIds: ReadonlySet<string>): string[] {
  return relationCardIds(cardProperty(card, propertyId)).filter((id) => !cardIds.has(id));
}

/**
 * The edges of one relation property among `cards`, in the order of the
 * cards and of their values. Identifiers of cards not among `cards`, and a
 * card naming itself, give none.
 */
export function relationEdges(cards: Iterable<Card>, propertyId: string): RelationEdge[] {
  const list = [...cards];
  const ids = new Set(list.map((card) => card.id));
  const edges: RelationEdge[] = [];
  for (const card of list) {
    for (const link of parseRelationValue(cardProperty(card, propertyId))) {
      if (link.card !== card.id && ids.has(link.card)) {
        edges.push({ from: link.card, to: card.id, kind: link.kind, lagDays: link.lagDays });
      }
    }
  }
  return edges;
}

type EdgeEndpoints = Pick<RelationEdge, 'from' | 'to'>;

function successorsOf(edges: readonly EdgeEndpoints[]): Map<string, string[]> {
  const next = new Map<string, string[]>();
  for (const { from, to } of edges) {
    const list = next.get(from);
    if (list) list.push(to);
    else next.set(from, [to]);
  }
  return next;
}

/**
 * The cards that `cardId` may not name without closing a loop: itself and
 * every card that comes after it, however far. Naming one of them adds an
 * edge from it to `cardId`, and there is a way back already.
 */
export function cardsClosingLoop(edges: readonly EdgeEndpoints[], cardId: string): Set<string> {
  const next = successorsOf(edges);
  const reached = new Set([cardId]);
  const waiting = [cardId];
  for (let id = waiting.pop(); id !== undefined; id = waiting.pop()) {
    for (const after of next.get(id) ?? []) {
      if (reached.has(after)) continue;
      reached.add(after);
      waiting.push(after);
    }
  }
  return reached;
}

/** Whether adding the edge `from` → `to` closes a loop. */
export function closesLoop(edges: readonly EdgeEndpoints[], from: string, to: string): boolean {
  return cardsClosingLoop(edges, to).has(from);
}

/**
 * The groups of cards that reach each other (strongly connected
 * components, Tarjan's algorithm without recursion, so that a long chain
 * does not run out of stack). Every card of `edges` is in one group.
 */
function reachingGroups(edges: readonly EdgeEndpoints[]): Map<string, number> {
  const next = successorsOf(edges);
  const nodes = [...new Set(edges.flatMap(({ from, to }) => [from, to]))];
  const index = new Map<string, number>();
  const low = new Map<string, number>();
  const group = new Map<string, number>();
  const stack: string[] = [];
  let counter = 0;
  let groups = 0;
  for (const root of nodes) {
    if (index.has(root)) continue;
    const path: { id: string; at: number }[] = [{ id: root, at: 0 }];
    index.set(root, counter);
    low.set(root, counter);
    counter += 1;
    stack.push(root);
    while (path.length > 0) {
      const top = path[path.length - 1] as { id: string; at: number };
      const after = next.get(top.id)?.[top.at];
      if (after !== undefined) {
        top.at += 1;
        if (!index.has(after)) {
          index.set(after, counter);
          low.set(after, counter);
          counter += 1;
          stack.push(after);
          path.push({ id: after, at: 0 });
        } else if (!group.has(after)) {
          low.set(top.id, Math.min(low.get(top.id) ?? 0, index.get(after) ?? 0));
        }
        continue;
      }
      path.pop();
      const parent = path[path.length - 1];
      if (parent) low.set(parent.id, Math.min(low.get(parent.id) ?? 0, low.get(top.id) ?? 0));
      if (low.get(top.id) !== index.get(top.id)) continue;
      for (let id = stack.pop(); id !== undefined; id = stack.pop()) {
        group.set(id, groups);
        if (id === top.id) break;
      }
      groups += 1;
    }
  }
  return group;
}

/** The edges that lie on a loop: both ends reach each other. */
export function edgesOnLoops<E extends EdgeEndpoints>(edges: readonly E[]): E[] {
  const group = reachingGroups(edges);
  return edges.filter(({ from, to }) => group.get(from) === group.get(to));
}

/** The first and last day a card takes by a date property, for a reader in `timeZone`. */
function daysOfCard(card: Card, template: PropertyTemplate, timeZone: string): Days | undefined {
  return propertyBehavior(template.type).days?.(cardProperty(card, template.id), card, timeZone);
}

/** The first and last day of something on the calendar. */
export interface Days {
  first: CalendarDate;
  last: CalendarDate;
}

/**
 * Whether a dependency constraint (`fs`, `ss`, `ff`, `sf` with `lagDays` in
 * whole calendar days) between `predecessor` and `successor` is violated:
 * - `fs`: `daysBetween(predecessor.last, successor.first) < lagDays`
 * - `ss`: `daysBetween(predecessor.first, successor.first) < lagDays`
 * - `ff`: `daysBetween(predecessor.last, successor.last) < lagDays`
 * - `sf`: `daysBetween(predecessor.first, successor.last) < lagDays`
 *
 * Equal boundary days (`daysBetween === lagDays`) satisfy the constraint; an
 * undated card (`undefined`) never violates it.
 */
export function isDependencyViolated(
  predecessor: Days | undefined,
  successor: Days | undefined,
  kind: RelationKind = 'fs',
  lagDays = 0,
): boolean {
  if (predecessor === undefined || successor === undefined) return false;
  const anchor = kind === 'fs' || kind === 'ff' ? predecessor.last : predecessor.first;
  const target = kind === 'fs' || kind === 'ss' ? successor.first : successor.last;
  return daysBetween(anchor, target) < lagDays;
}

/**
 * Whether `after` is out of order with `before` under dependency `kind` and
 * `lagDays` (whole calendar days). Same day (`daysBetween === lagDays`) is in
 * order; an undated card is never out of order.
 */
export function daysOutOfOrder(
  before: Days | undefined,
  after: Days | undefined,
  kind: RelationKind = 'fs',
  lagDays = 0,
): boolean {
  return isDependencyViolated(before, after, kind, lagDays);
}

/**
 * Whether the dates of `after` are out of order with those of `before`, by a
 * date property, relation kind, and lag in whole calendar days. A value with a
 * time counts by the day it falls on in `timeZone`. Equal boundary days are in
 * order; a card without a date is never out of order.
 */
export function isOutOfOrder(
  before: Card,
  after: Card,
  template: PropertyTemplate,
  timeZone: string,
  kind: RelationKind = 'fs',
  lagDays = 0,
): boolean {
  return isDependencyViolated(
    daysOfCard(before, template, timeZone),
    daysOfCard(after, template, timeZone),
    kind,
    lagDays,
  );
}

/**
 * The edges whose two cards are out of order, by days worked out already
 * (a chart has them for its bars): `daysOf` answers undefined for a card
 * without a date.
 */
export function edgesOutOfOrderByDays(
  edges: readonly RelationEdge[],
  daysOf: (cardId: string) => Days | undefined,
): RelationEdge[] {
  return edges.filter(({ from, to, kind, lagDays }) =>
    isDependencyViolated(daysOf(from), daysOf(to), kind, lagDays),
  );
}

/** The edges whose two cards are out of order by a date property. */
export function edgesOutOfOrder(
  cards: ReadonlyMap<string, Card>,
  edges: readonly RelationEdge[],
  template: PropertyTemplate,
  timeZone: string,
): RelationEdge[] {
  return edges.filter(({ from, to, kind, lagDays }) => {
    const before = cards.get(from);
    const after = cards.get(to);
    return before !== undefined && after !== undefined
      ? isOutOfOrder(before, after, template, timeZone, kind, lagDays)
      : false;
  });
}

/** One successor card's shifted date span produced by {@link cascadeAutoShift}. */
export interface AutoShiftMove {
  cardId: string;
  from: Days;
  to: Days;
  shiftDays: number;
}

export interface AutoShiftResult {
  /** Violated successor cards shifted forward in topological order (excluding `rootId`). */
  moves: AutoShiftMove[];
  /** True when a dependency cycle reachable from `rootId` was detected and safely skipped. */
  cycleDetected: boolean;
}

const LAST_CALENDAR_DAY = calendarDate(9999, 12, 31);

function forwardDeficit(pred: Days, succ: Days, edge: RelationEdge): number {
  if (!isDependencyViolated(pred, succ, edge.kind, edge.lagDays)) return 0;
  const anchor = edge.kind === 'fs' || edge.kind === 'ff' ? pred.last : pred.first;
  const target = edge.kind === 'fs' || edge.kind === 'ss' ? succ.first : succ.last;
  return Math.max(0, edge.lagDays - daysBetween(anchor, target));
}

function buildReachableDag(
  edges: readonly RelationEdge[],
  rootId: string,
): {
  reachable: Set<string>;
  outgoing: Map<string, RelationEdge[]>;
  incoming: Map<string, RelationEdge[]>;
  inDegree: Map<string, number>;
  cycleDetected: boolean;
} {
  const loopNodes = new Set(edgesOnLoops(edges).flatMap(({ from, to }) => [from, to]));
  const outgoing = new Map<string, RelationEdge[]>();
  for (const edge of edges) {
    const list = outgoing.get(edge.from);
    if (list) list.push(edge);
    else outgoing.set(edge.from, [edge]);
  }
  let cycleDetected = loopNodes.has(rootId);
  const reachable = new Set<string>([rootId]);
  const stack = [rootId];
  for (let current = stack.pop(); current !== undefined; current = stack.pop()) {
    for (const edge of outgoing.get(current) ?? []) {
      if (edge.to === rootId || loopNodes.has(edge.to)) {
        cycleDetected = true;
        continue;
      }
      if (!reachable.has(edge.to)) {
        reachable.add(edge.to);
        stack.push(edge.to);
      }
    }
  }
  const inDegree = new Map<string, number>();
  const incoming = new Map<string, RelationEdge[]>();
  for (const id of reachable) inDegree.set(id, 0);
  for (const id of reachable) {
    for (const edge of outgoing.get(id) ?? []) {
      if (edge.to === rootId || !reachable.has(edge.to)) continue;
      inDegree.set(edge.to, (inDegree.get(edge.to) ?? 0) + 1);
      const list = incoming.get(edge.to);
      if (list) list.push(edge);
      else incoming.set(edge.to, [edge]);
    }
  }
  return { reachable, outgoing, incoming, inDegree, cycleDetected };
}

/**
 * Computes cascading forward shifts for successor cards in topological order
 * when `rootId` is delayed to `nextRootDays`, preserving each card's duration
 * and stopping safely without infinite loops whenever a cycle is encountered.
 *
 * When `canAccept` is provided, each candidate shift is validated before being
 * recorded or propagated to downstream successors (e.g. to prevent an
 * unencodable year-9999 timestamp shift from pushing downstream cards).
 */
export function cascadeAutoShift(
  edges: readonly RelationEdge[],
  daysOf: (cardId: string) => Days | undefined,
  rootId: string,
  nextRootDays: Days,
  previousRootDays?: Days,
  canAccept?: (cardId: string, nextDays: Days) => boolean,
): AutoShiftResult {
  if (
    previousRootDays &&
    nextRootDays.first <= previousRootDays.first &&
    nextRootDays.last <= previousRootDays.last
  ) {
    return { moves: [], cycleDetected: false };
  }
  const dag = buildReachableDag(edges, rootId);
  const currentDays = new Map<string, Days>([[rootId, nextRootDays]]);
  const changed = new Set<string>([rootId]);
  const moves: AutoShiftMove[] = [];
  const queue = [...dag.inDegree.entries()].flatMap(([id, deg]) => (deg === 0 ? [id] : []));
  let visited = 0;
  for (const id of queue) {
    visited += 1;
    const before = id === rootId ? undefined : daysOf(id);
    if (before !== undefined) {
      let maxDeficit = 0;
      for (const edge of dag.incoming.get(id) ?? []) {
        if (!changed.has(edge.from)) continue;
        const pred = currentDays.get(edge.from) ?? daysOf(edge.from);
        if (!pred) continue;
        maxDeficit = Math.max(maxDeficit, forwardDeficit(pred, before, edge));
      }
      const shiftDays = Math.min(
        maxDeficit,
        Math.max(0, daysBetween(before.last, LAST_CALENDAR_DAY)),
      );
      if (shiftDays > 0) {
        const shifted: Days = {
          first: addDays(before.first, shiftDays),
          last: addDays(before.last, shiftDays),
        };
        if (canAccept === undefined || canAccept(id, shifted)) {
          currentDays.set(id, shifted);
          changed.add(id);
          moves.push({ cardId: id, from: before, to: shifted, shiftDays });
        }
      }
    }
    for (const edge of dag.outgoing.get(id) ?? []) {
      if (edge.to === rootId || !dag.reachable.has(edge.to)) continue;
      const nextDegree = (dag.inDegree.get(edge.to) ?? 0) - 1;
      dag.inDegree.set(edge.to, nextDegree);
      if (nextDegree === 0) queue.push(edge.to);
    }
  }
  return { moves, cycleDetected: dag.cycleDetected || visited < dag.reachable.size };
}
