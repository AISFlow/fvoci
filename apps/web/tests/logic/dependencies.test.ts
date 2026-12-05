/**
 * The cards as a graph by one relation property: edges, identifiers of
 * deleted cards, loops (closing a new one, finding those that are there) and
 * dates out of order.
 */
import fc from 'fast-check';
import { describe, expect, it } from 'vitest';

import { addDays, type CalendarDate } from '$lib/logic/dates.ts';
import {
  cardsClosingLoop,
  cascadeAutoShift,
  cutIds,
  edgesOnLoops,
  isDependencyViolated,
  relationEdges,
  valuesOfCopy,
  type Days,
  type RelationEdge,
} from '$lib/logic/dependencies.ts';
import {
  createCard,
  RELATION_KINDS,
  RELATION_LIMIT,
  relationLink,
  setCardProperty,
  type Card,
  type PropertyTemplate,
  type PropertyValue,
  type RelationKind,
  type RelationLink,
} from '$lib/logic/wire.ts';

const AFTER = 'after';
const DUE: PropertyTemplate = { id: 'due', name: 'Due', type: 'date', options: [] };

type LinkInput = string | RelationLink;

function card(id: string, after?: LinkInput[], due?: PropertyValue): Card {
  const made = createCard();
  made.id = id;
  if (after) {
    setCardProperty(
      made,
      AFTER,
      after.map((item) => (typeof item === 'string' ? relationLink(item) : item)),
    );
  }
  if (due !== undefined) setCardProperty(made, 'due', due);
  return made;
}

const edge = (from: string, to: string, kind: RelationKind = 'fs', lagDays = 0): RelationEdge => ({
  from,
  to,
  kind,
  lagDays,
});

/** A chain a → b → c …: each card names the one before it. */
function chain(length: number): RelationEdge[] {
  return Array.from({ length: length - 1 }, (_, at) =>
    edge(`n${String(at)}`, `n${String(at + 1)}`),
  );
}

describe('edges', () => {
  it('go from the card named to the card that names it', () => {
    const cards = [card('a'), card('b', ['a']), card('c', ['a', 'b'])];
    expect(relationEdges(cards, AFTER)).toEqual([edge('a', 'b'), edge('a', 'c'), edge('b', 'c')]);
  });

  it('leave out deleted cards, the card itself and a card named twice', () => {
    const cards = [card('a'), card('b', ['gone', 'b', 'a', 'a'])];
    expect(relationEdges(cards, AFTER)).toEqual([edge('a', 'b')]);
  });

  it('come from a relation value only: a text, legacy string array, or another property gives none', () => {
    const odd = card('b');
    setCardProperty(odd, AFTER, 'a');
    setCardProperty(odd, 'other', [relationLink('a')]);
    const legacy = card('c');
    setCardProperty(legacy, AFTER, ['a']);
    expect(relationEdges([card('a'), odd, legacy], AFTER)).toEqual([]);
  });

  it('carry each link kind and lagDays into the graph edges', () => {
    const cards = [
      card('a'),
      card('b', [relationLink('a', 'ss', -2)]),
      card('c', [relationLink('a', 'ff', 0), relationLink('b', 'sf', 5)]),
    ];
    expect(relationEdges(cards, AFTER)).toEqual([
      edge('a', 'b', 'ss', -2),
      edge('a', 'c', 'ff', 0),
      edge('b', 'c', 'sf', 5),
    ]);
  });

  it('cut identifiers are the ones that name no card that is there', () => {
    const ids = new Set(['a', 'b']);
    expect(cutIds(card('b', ['gone', 'a', 'lost']), AFTER, ids)).toEqual(['gone', 'lost']);
    expect(cutIds(card('a'), AFTER, ids)).toEqual([]);
  });
});

describe('closing a loop', () => {
  /** Whether an edge from `from` to `to` would close a loop, as a relation's picker asks it. */
  const closesLoop = (edges: readonly RelationEdge[], from: string, to: string): boolean =>
    cardsClosingLoop(edges, to).has(from);

  it('is refused for the edge that turns two cards around, regardless of kind or lag', () => {
    const edges = [edge('a', 'b', 'ss', -3)];
    expect(closesLoop(edges, 'b', 'a')).toBe(true);
    expect(closesLoop(edges, 'a', 'b')).toBe(false);
    const mixedRing = [
      edge('a', 'b', 'fs', 0),
      edge('b', 'c', 'ss', 2),
      edge('c', 'd', 'ff', -1),
      edge('d', 'a', 'sf', 4),
    ];
    expect(edgesOnLoops(mixedRing)).toEqual(mixedRing);
  });

  it('is refused for a card naming itself', () => {
    expect(closesLoop([], 'a', 'a')).toBe(true);
  });

  it('is found at the end of a long chain', () => {
    const edges = chain(20_000);
    expect(closesLoop(edges, 'n19999', 'n0')).toBe(true);
    expect(closesLoop(edges, 'n0', 'n19999')).toBe(false);
  });

  it('is found through one of several branches, and a second way forward is no loop', () => {
    // a → b → d, a → c → d, d → e
    const edges = [edge('a', 'b'), edge('a', 'c'), edge('b', 'd'), edge('c', 'd'), edge('d', 'e')];
    expect(closesLoop(edges, 'e', 'c')).toBe(true);
    expect(closesLoop(edges, 'e', 'a')).toBe(true);
    expect(closesLoop(edges, 'b', 'c')).toBe(false);
    expect(closesLoop(edges, 'a', 'e')).toBe(false);
    expect([...cardsClosingLoop(edges, 'b')].sort()).toEqual(['b', 'd', 'e']);
  });

  it('agrees with walking every path, on generated graphs', () => {
    const graph = fc.array(fc.tuple(fc.nat(7), fc.nat(7)), { maxLength: 20 });
    fc.assert(
      fc.property(graph, fc.nat(7), fc.nat(7), (pairs, from, to) => {
        const edges = pairs.map(([a, b]) => edge(String(a), String(b)));
        expect(closesLoop(edges, String(from), String(to))).toBe(
          from === to || reaches(edges, String(to), String(from)),
        );
      }),
    );
  });
});

/** Whether `to` can be reached from `from` by one edge or more, the slow way. */
function reaches(edges: readonly RelationEdge[], from: string, to: string): boolean {
  const seen = new Set<string>();
  const visit = (id: string): boolean =>
    edges.some((each) => {
      if (each.from !== id || seen.has(each.to)) return false;
      seen.add(each.to);
      return each.to === to || visit(each.to);
    });
  return visit(from);
}

describe('loops that are there', () => {
  it('are the edges whose two cards reach each other', () => {
    // a ⇄ b, then b → c → d → b, and e hangs off c.
    const edges = [
      edge('a', 'b'),
      edge('b', 'a'),
      edge('b', 'c'),
      edge('c', 'd'),
      edge('d', 'b'),
      edge('c', 'e'),
      edge('x', 'y'),
    ];
    expect(edgesOnLoops(edges)).toEqual(edges.slice(0, 5));
  });

  it('are found around a long ring without running out of stack', () => {
    const ring = [...chain(20_000), edge('n19999', 'n0')];
    expect(edgesOnLoops(ring)).toHaveLength(20_000);
    expect(edgesOnLoops(chain(20_000))).toEqual([]);
  });

  it('agree with walking every path, on generated graphs', () => {
    const graph = fc.array(fc.tuple(fc.nat(6), fc.nat(6)), { maxLength: 18 });
    fc.assert(
      fc.property(graph, (pairs) => {
        const edges = pairs.map(([a, b]) => edge(String(a), String(b)));
        const slow = edges.filter(({ from, to }) => from === to || reaches(edges, to, from));
        expect(edgesOnLoops(edges)).toEqual(slow);
      }),
    );
  });
});

describe('dates out of order', () => {
  describe('4 relation kinds × lagDays × card shapes matrix', () => {
    const span = (first: string, last = first): Days => ({
      first: first as CalendarDate,
      last: last as CalendarDate,
    });

    it('isDependencyViolated matches all 4 kinds × lags and handles undated spans', () => {
      const pred = span('2026-04-10', '2026-04-14');
      expect(isDependencyViolated(undefined, pred, 'fs', 0)).toBe(false);
      expect(isDependencyViolated(pred, undefined, 'ss', 2)).toBe(false);
      // FS +2: successor must start >= Apr 16
      expect(isDependencyViolated(pred, span('2026-04-15', '2026-04-18'), 'fs', 2)).toBe(true);
      expect(isDependencyViolated(pred, span('2026-04-16', '2026-04-18'), 'fs', 2)).toBe(false);
      // SS +1: successor must start >= Apr 11
      expect(isDependencyViolated(pred, span('2026-04-10', '2026-04-18'), 'ss', 1)).toBe(true);
      expect(isDependencyViolated(pred, span('2026-04-11', '2026-04-18'), 'ss', 1)).toBe(false);
      // FF -1: successor must end >= Apr 13
      expect(isDependencyViolated(pred, span('2026-04-08', '2026-04-12'), 'ff', -1)).toBe(true);
      expect(isDependencyViolated(pred, span('2026-04-08', '2026-04-13'), 'ff', -1)).toBe(false);
      // SF +5: successor must end >= Apr 15
      expect(isDependencyViolated(pred, span('2026-04-12', '2026-04-14'), 'sf', 5)).toBe(true);
      expect(isDependencyViolated(pred, span('2026-04-12', '2026-04-15'), 'sf', 5)).toBe(false);
    });
  });
});

describe('cascadeAutoShift', () => {
  const span = (first: string, last = first): Days => ({
    first: first as CalendarDate,
    last: last as CalendarDate,
  });

  it('shifts violated successors across FS, SS, FF, and SF while preserving each card duration', () => {
    // A: Mar 10..12 -> delayed to Mar 15..17 (+5 days)
    // B (FS +1 after A): Mar 13..16 (3-day span) -> must start Mar 18 => Mar 18..21 (+5)
    // C (SS +2 after B): Mar 16..16 (milestone) -> must start Mar 20 => Mar 20..20 (+4)
    // D (FF -1 after C): Mar 16..18 (2-day span) -> must end >= Mar 19 => Mar 17..19 (+1)
    // E (SF +4 after D): Mar 18..20 (2-day span) -> must end >= Mar 21 => Mar 19..21 (+1)
    // F (FS 0 after E): Mar 25..26 -> already >= Mar 21, untouched!
    const spans: Record<string, Days> = {
      a: span('2026-03-10', '2026-03-12'),
      b: span('2026-03-13', '2026-03-16'),
      c: span('2026-03-16', '2026-03-16'),
      d: span('2026-03-16', '2026-03-18'),
      e: span('2026-03-18', '2026-03-20'),
      f: span('2026-03-25', '2026-03-26'),
    };
    const edges = [
      edge('a', 'b', 'fs', 1),
      edge('b', 'c', 'ss', 2),
      edge('c', 'd', 'ff', -1),
      edge('d', 'e', 'sf', 4),
      edge('e', 'f', 'fs', 0),
    ];
    const result = cascadeAutoShift(
      edges,
      (id) => spans[id],
      'a',
      span('2026-03-15', '2026-03-17'),
      spans.a,
    );
    expect(result.cycleDetected).toBe(false);
    expect(result.moves).toEqual([
      { cardId: 'b', from: spans.b, to: span('2026-03-18', '2026-03-21'), shiftDays: 5 },
      { cardId: 'c', from: spans.c, to: span('2026-03-20', '2026-03-20'), shiftDays: 4 },
      { cardId: 'd', from: spans.d, to: span('2026-03-17', '2026-03-19'), shiftDays: 1 },
      { cardId: 'e', from: spans.e, to: span('2026-03-19', '2026-03-21'), shiftDays: 1 },
    ]);
  });

  it('resolves diamond DAGs in topological order using the maximum required shift in both edge orders', () => {
    // A -> B (FS +1), A -> C (FS +4), B -> D (FS 0), C -> D (FS +2)
    const spans: Record<string, Days> = {
      a: span('2026-05-01', '2026-05-02'),
      b: span('2026-05-03', '2026-05-05'),
      c: span('2026-05-06', '2026-05-07'),
      d: span('2026-05-09', '2026-05-12'),
    };
    // Binding predecessor (`c -> d`) second vs first must yield identical final shifts for `d`.
    const bindingSecond = [
      edge('a', 'b', 'fs', 1),
      edge('a', 'c', 'fs', 4),
      edge('b', 'd', 'fs', 0),
      edge('c', 'd', 'fs', 2),
    ];
    const bindingFirst = [
      edge('a', 'c', 'fs', 4),
      edge('a', 'b', 'fs', 1),
      edge('c', 'd', 'fs', 2),
      edge('b', 'd', 'fs', 0),
    ];
    for (const [label, edges] of [
      ['binding-second', bindingSecond],
      ['binding-first', bindingFirst],
    ] as const) {
      // Delay A to May 05..06:
      // B needs May 07..09 (+4) -> D needs >= May 09 (0 from B)
      // C needs May 10..11 (+4) -> D needs >= May 13 (+4 from C!)
      const result = cascadeAutoShift(
        edges,
        (id) => spans[id],
        'a',
        span('2026-05-05', '2026-05-06'),
        spans.a,
      );
      expect(result.cycleDetected, label).toBe(false);
      const byCard = Object.fromEntries(
        result.moves.map((m) => [m.cardId, [m.to.first, m.to.last]]),
      );
      expect(byCard, label).toEqual({
        b: ['2026-05-07', '2026-05-09'],
        c: ['2026-05-10', '2026-05-11'],
        d: ['2026-05-13', '2026-05-16'],
      });
    }
  });

  it('stops propagating to downstream successors when canAccept rejects a candidate shift', () => {
    const spans: Record<string, Days> = {
      a: span('2026-05-01', '2026-05-02'),
      b: span('2026-05-03', '2026-05-04'),
      c: span('2026-05-04', '2026-05-05'),
      e: span('2026-05-03', '2026-05-04'),
      d: span('2026-05-04', '2026-05-06'),
    };
    // Chain a -> b -> c: rejecting b stops c from shifting
    const chainResult = cascadeAutoShift(
      [edge('a', 'b', 'fs', 0), edge('b', 'c', 'fs', 0)],
      (id) => spans[id],
      'a',
      span('2026-05-06', '2026-05-07'),
      spans.a,
      (id) => id !== 'b',
    );
    expect(chainResult).toEqual({ moves: [], cycleDetected: false });

    // Diamond a -> b -> d (b rejected, would need +10) and a -> e -> d (e accepted, needs +4)
    const diamondResult = cascadeAutoShift(
      [
        edge('a', 'b', 'fs', 5),
        edge('b', 'd', 'fs', 5),
        edge('a', 'e', 'fs', 0),
        edge('e', 'd', 'fs', 0),
      ],
      (id) => spans[id],
      'a',
      span('2026-05-06', '2026-05-07'),
      spans.a,
      (id) => id !== 'b',
    );
    expect(diamondResult.moves.map((m) => [m.cardId, m.to.first, m.to.last])).toEqual([
      ['e', '2026-05-07', '2026-05-08'],
      ['d', '2026-05-08', '2026-05-10'],
    ]);
  });

  it('does not shift successors when the predecessor is dragged earlier', () => {
    const spans: Record<string, Days> = {
      a: span('2026-05-10', '2026-05-12'),
      b: span('2026-05-11', '2026-05-13'),
    };
    const result = cascadeAutoShift(
      [edge('a', 'b', 'fs', 0)],
      (id) => spans[id],
      'a',
      span('2026-05-08', '2026-05-10'),
      spans.a,
    );
    expect(result).toEqual({ moves: [], cycleDetected: false });
  });

  it('detects direct, downstream, and large cycles and stops safely without infinite loops', () => {
    const spans: Record<string, Days> = {
      a: span('2026-06-01', '2026-06-02'),
      k: span('2026-06-02', '2026-06-03'),
      b: span('2026-06-03', '2026-06-04'),
      c: span('2026-06-04', '2026-06-05'),
      d: span('2026-06-02', '2026-06-04'),
    };
    // Direct cycle A <-> B plus acyclic branch A -> D
    const direct = cascadeAutoShift(
      [edge('a', 'b'), edge('b', 'a'), edge('a', 'd')],
      (id) => spans[id],
      'a',
      span('2026-06-05', '2026-06-06'),
      spans.a,
    );
    expect(direct.cycleDetected).toBe(true);
    expect(direct.moves).toEqual([
      { cardId: 'd', from: spans.d, to: span('2026-06-06', '2026-06-08'), shiftDays: 4 },
    ]);

    // Downstream cycle A -> K -> B <-> C: K shifts, B <-> C safely skipped
    const downstream = cascadeAutoShift(
      [edge('a', 'k'), edge('k', 'b'), edge('b', 'c'), edge('c', 'b')],
      (id) => spans[id],
      'a',
      span('2026-06-05', '2026-06-06'),
      spans.a,
    );
    expect(downstream.cycleDetected).toBe(true);
    expect(downstream.moves).toEqual([
      { cardId: 'k', from: spans.k, to: span('2026-06-06', '2026-06-07'), shiftDays: 4 },
    ]);

    // 5,000-node ring: terminates immediately without stack overflow
    const bigRing = [...chain(5000), edge('n4999', 'n0')];
    const ringResult = cascadeAutoShift(
      bigRing,
      () => span('2026-06-01'),
      'n0',
      span('2026-06-10'),
      span('2026-06-01'),
    );
    expect(ringResult).toEqual({ moves: [], cycleDetected: true });
  });

  it('always terminates, preserves durations, and satisfies post-shift acyclic constraints on generated graphs', () => {
    const arbEdge = fc.record({
      from: fc.nat(5).map(String),
      to: fc.nat(5).map(String),
      kind: fc.constantFrom(...RELATION_KINDS),
      lagDays: fc.integer({ min: -4, max: 4 }),
    });
    fc.assert(
      fc.property(
        fc.array(arbEdge, { maxLength: 14 }),
        fc.integer({ min: 1, max: 10 }),
        (raw, delay) => {
          const edges = raw.filter((e) => e.from !== e.to);
          const rootStart = '2026-07-01' as CalendarDate;
          const rootBefore: Days = { first: rootStart, last: rootStart };
          const initial = new Map<string, Days>([['0', rootBefore]]);
          for (let i = 1; i <= 5; i += 1) {
            const start = addDays(rootStart, i * 2);
            initial.set(String(i), { first: start, last: addDays(start, i % 3) });
          }
          const rootNext: Days = {
            first: addDays(rootBefore.first, delay),
            last: addDays(rootBefore.last, delay),
          };
          const result = cascadeAutoShift(
            edges,
            (id) => initial.get(id),
            '0',
            rootNext,
            rootBefore,
          );
          const finalDays = new Map<string, Days>(initial);
          finalDays.set('0', rootNext);
          const changed = new Set<string>(['0']);
          const seen = new Set<string>();
          for (const move of result.moves) {
            expect(seen.has(move.cardId)).toBe(false);
            seen.add(move.cardId);
            changed.add(move.cardId);
            finalDays.set(move.cardId, move.to);
            expect(move.shiftDays).toBeGreaterThan(0);
            const beforeLen = addDays(move.from.first, 0);
            expect(beforeLen).toBe(move.from.first);
            // Exact duration in days preserved
            expect(addDays(move.to.first, 0) > move.from.first).toBe(true);
            expect(addDays(move.from.first, move.shiftDays)).toBe(move.to.first);
            expect(addDays(move.from.last, move.shiftDays)).toBe(move.to.last);
          }
          // Every acyclic edge leaving a shifted node must satisfy its dependency constraint
          const loopNodes = new Set(edgesOnLoops(edges).flatMap(({ from, to }) => [from, to]));
          for (const e of edges) {
            if (!changed.has(e.from) || e.to === '0' || loopNodes.has(e.to)) continue;
            expect(
              isDependencyViolated(finalDays.get(e.from), finalDays.get(e.to), e.kind, e.lagDays),
            ).toBe(false);
          }
        },
      ),
    );
  });
});

describe('the values of a copy of a card', () => {
  const RELATION: PropertyTemplate = { id: AFTER, name: 'After', type: 'relation', options: [] };

  it('name the cards that are there, each once, preserving kind and lagDays, not the card copied, at most the limit', () => {
    const source = card('source', [
      relationLink('a', 'ss', -2),
      relationLink('gone', 'ff', 3),
      relationLink('source', 'fs', 0),
      relationLink('a', 'sf', 9),
      relationLink('b', 'ff', 4),
    ]);
    setCardProperty(source, 'text', ['x', 'x']);
    const there = new Set(['source', 'a', 'b']);
    expect(valuesOfCopy(source, [RELATION, DUE], there)).toEqual({
      [AFTER]: [relationLink('a', 'ss', -2), relationLink('b', 'ff', 4)],
      text: ['x', 'x'],
    });
    const many = Array.from({ length: RELATION_LIMIT + 5 }, (_, at) =>
      relationLink(`c${String(at)}`, 'ss', at % 3),
    );
    const crowded = valuesOfCopy(
      card('source', many),
      [RELATION],
      new Set(many.map((link) => link.card)),
    );
    expect(crowded[AFTER]).toEqual(many.slice(0, RELATION_LIMIT));
  });

  it('leave a card without a relation value as it is, and drop stale relation link lists on non-relation properties', () => {
    expect(valuesOfCopy(card('source'), [RELATION], new Set())).toEqual({});
    const stale = card('source');
    setCardProperty(stale, 'note', [relationLink('a', 'ss', 2)]);
    expect(
      valuesOfCopy(
        stale,
        [{ id: 'note', name: 'Note', type: 'text', options: [] }],
        new Set(['a']),
      ),
    ).toEqual({});
  });
});
