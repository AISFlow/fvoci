/**
 * The sections of two years' filings paired, the prior year's (`FY t-1`)
 * with the current year's (`FY t`): first those whose titles are the same
 * and found once on each side, then those whose texts are (a note renamed),
 * then the rest by a score, the best first.
 * The score weighs how alike the titles are (similar.ts) most, the note's
 * number as a hint (the same number, or one within three: notes move when
 * one is put in before them), and how alike the texts are. A title shared
 * outweighs a number shared: a note put in as `Note 11` pairs with nothing,
 * while the old `Note 11 — Contingencies` pairs with `Note 12 — Commitments
 * and Contingencies`. An item is known by its number: 1A is always the risk
 * factors, and two items of different numbers are never paired, however
 * alike their titles and texts (`Not applicable.`).
 *
 * Each pair is added, removed, modified, or unchanged; a note or an item
 * whose number changed carries the shift (`14 → 15`) whatever its status. A
 * section that only moved to another number is unchanged; one whose cells
 * moved (a tab more or less) has changed, though its words did not. Pairs
 * come in the current year's order, each removed section after the one it
 * followed.
 */
import { squash, squashCells } from '../parse/clean.ts';
import type { Section, SectionKind } from '../parse/segment.ts';

import { dice, letterPairs, normalLabel, wordSet } from './similar.ts';

export type PairStatus = 'added' | 'removed' | 'modified' | 'unchanged';

/** A section of one year and its counterpart in the other, when it has one. */
export interface Pair {
  /** Tells it apart among the pairs of one comparison. */
  id: string;
  prior: Section | undefined;
  current: Section | undefined;
  status: PairStatus;
  /** The note's or item's number in each year, when it changed. */
  shift: { from: string; to: string } | undefined;
}

type Group = 'note' | 'item' | 'audit' | 'other';

const GROUP: Record<SectionKind, Group> = {
  note: 'note',
  item: 'item',
  kam: 'audit',
  cam: 'audit',
  heading: 'other',
  block: 'other',
};

/** Below this score two sections are no pair. */
export const PAIR_SCORE = 0.42;
/** At most this many pairs of texts are compared word by word in one alignment. */
const TEXT_COMPARISONS = 40_000;
/** The words of a text compared. */
const TEXT_WORDS = 300;

interface Prepared {
  section: Section;
  group: Group;
  label: string;
  pairs: Set<string>;
  words: Set<string> | undefined;
  number: number | undefined;
}

function prepare(section: Section): Prepared {
  const label = normalLabel(section.label);
  const number = section.number === undefined ? undefined : Number.parseInt(section.number, 10);
  return {
    section,
    group: GROUP[section.kind],
    label,
    pairs: letterPairs(label),
    words: undefined,
    number: Number.isFinite(number) ? number : undefined,
  };
}

/** What two sections are paired by when their titles are the same: their group, and an item's number. */
function titleKey(side: Prepared): string {
  const { group, section, label } = side;
  return group === 'item' ? `item|${section.number ?? ''}` : `${group}|${label}`;
}

/** Under this many characters, two texts the same say too little to pair their sections. */
const TELLING_TEXT = 40;

/** What two sections are paired by when their texts are the same: their group, and a text that tells; an item, by its number alone. */
function textKey(side: Prepared): string | undefined {
  if (side.group === 'item') return undefined;
  const text = squash(side.section.body);
  return text.length < TELLING_TEXT ? undefined : `${side.group}|${text}`;
}

/** Pairs the sections not yet paired whose `key` is found once on each side. */
function pairExact(
  a: readonly Prepared[],
  b: readonly Prepared[],
  matched: Map<number, number>,
  key: (side: Prepared) => string | undefined,
): void {
  const taken = new Set(matched.values());
  const count = (sides: readonly Prepared[], skip: (at: number) => boolean) => {
    const by = new Map<string, number[]>();
    sides.forEach((side, at) => {
      const found = skip(at) ? undefined : key(side);
      if (found !== undefined) by.set(found, [...(by.get(found) ?? []), at]);
    });
    return by;
  };
  const before = count(a, (at) => matched.has(at));
  const after = count(b, (at) => taken.has(at));
  for (const [found, priors] of before) {
    const currents = after.get(found);
    if (priors.length === 1 && currents?.length === 1)
      matched.set(priors[0] ?? 0, currents[0] ?? 0);
  }
}

/** Scores pairs, spending at most `TEXT_COMPARISONS` comparisons of texts across a whole alignment. */
class Scorer {
  #texts = TEXT_COMPARISONS;

  score(p: Prepared, c: Prepared): number {
    if (p.group !== c.group) return -1;
    if (p.group === 'item' && p.section.number !== c.section.number) return -1;
    const bothBare = p.label === '' && c.label === '';
    const title = bothBare
      ? p.section.number === c.section.number
        ? 1
        : 0
      : dice(p.pairs, c.pairs);
    let hint = 0;
    if (p.section.number !== undefined && p.section.number === c.section.number) {
      hint = p.group === 'item' ? 0.4 : 0.15;
    } else if (
      p.number !== undefined &&
      c.number !== undefined &&
      Math.abs(p.number - c.number) <= 3
    ) {
      hint = 0.05;
    }
    const head = 0.5 * title + hint;
    if (head < 0.15 || this.#texts <= 0) return head;
    this.#texts -= 1;
    p.words ??= wordSet(p.section.body, TEXT_WORDS);
    c.words ??= wordSet(c.section.body, TEXT_WORDS);
    return head + 0.35 * dice(p.words, c.words);
  }
}

/** Pairs what is left, the best scores first, ties by nearer places. */
function pairScored(
  a: readonly Prepared[],
  b: readonly Prepared[],
  matched: Map<number, number>,
): void {
  const taken = new Set(matched.values());
  const scorer = new Scorer();
  const candidates: { p: number; c: number; score: number }[] = [];
  a.forEach((p, pi) => {
    if (matched.has(pi)) return;
    b.forEach((c, ci) => {
      if (taken.has(ci)) return;
      const score = scorer.score(p, c);
      if (score >= PAIR_SCORE) candidates.push({ p: pi, c: ci, score });
    });
  });
  candidates.sort(
    (x, y) =>
      y.score - x.score || Math.abs(x.p - x.c) - Math.abs(y.p - y.c) || x.p - y.p || x.c - y.c,
  );
  for (const { p, c } of candidates) {
    if (matched.has(p) || taken.has(c)) continue;
    matched.set(p, c);
    taken.add(c);
  }
}

/** The pair of two sections, or of one alone. */
function pairOf(prior: Section | undefined, current: Section | undefined): Pair {
  const id = `${prior?.index ?? '-'}:${current?.index ?? '-'}`;
  if (!prior || !current) {
    return { id, prior, current, status: prior ? 'removed' : 'added', shift: undefined };
  }
  const same =
    squashCells(prior.body) === squashCells(current.body) &&
    normalLabel(prior.label) === normalLabel(current.label);
  const numbered = prior.kind === 'note' || prior.kind === 'item';
  const moved = numbered && prior.number !== undefined && current.number !== undefined;
  return {
    id,
    prior,
    current,
    status: same ? 'unchanged' : 'modified',
    shift:
      moved && prior.number !== current.number
        ? { from: prior.number ?? '', to: current.number ?? '' }
        : undefined,
  };
}

/** The pairs in the current year's order, each removed section after the one it followed. */
function inOrder(
  prior: readonly Section[],
  current: readonly Section[],
  matched: Map<number, number>,
): Pair[] {
  const priorOf = new Map([...matched].map(([p, c]) => [c, p]));
  const pairs: Pair[] = [];
  let next = 0;
  const removedUpTo = (end: number): void => {
    for (; next < end; next += 1) {
      if (!matched.has(next)) pairs.push(pairOf(prior[next], undefined));
    }
  };
  current.forEach((section, at) => {
    const p = priorOf.get(at);
    if (p !== undefined) removedUpTo(p);
    pairs.push(pairOf(p === undefined ? undefined : prior[p], section));
  });
  removedUpTo(prior.length);
  return pairs;
}

/** The sections of the prior year paired with those of the current year. */
export function alignSections(prior: readonly Section[], current: readonly Section[]): Pair[] {
  const a = prior.map(prepare);
  const b = current.map(prepare);
  const matched = new Map<number, number>();
  pairExact(a, b, matched, titleKey);
  pairExact(a, b, matched, textKey);
  pairScored(a, b, matched);
  return inOrder(prior, current, matched);
}
