/**
 * Two years of a filing compared: each cut into sections (segment.ts), the
 * sections paired (align.ts), each pair's sentences taken out and written
 * anew (sentences.ts) and its signals of risk (risk.ts), and what is
 * counted of them: the pairs by status, and the pairs by signal. Done once,
 * when the reader asks; the redline of a pair (redline.ts) and its figures
 * (figures.ts) are found when the pair is opened or a report is made.
 */
import { segment, type Segmented } from '../parse/segment.ts';

import { alignSections, type Pair, type PairStatus } from './align.ts';
import { RISK_KINDS, risksOf, type RiskKind } from './risk.ts';
import { keptToShow, sentenceChanges, type SentenceChanges } from './sentences.ts';
import { normalLabel } from './similar.ts';

/** A heading written anew: the section's title in each year. */
export interface Renamed {
  from: string;
  to: string;
}

/** A pair with what changed in it and the signals it carries. */
export interface ComparedPair extends Pair {
  /** Its sentences taken out and written anew, the first `MAX_CHANGED_SENTENCES` of each. */
  changes: SentenceChanges;
  risks: RiskKind[];
  /** Its heading, when the words of it changed (not its number alone); else undefined. */
  renamed?: Renamed;
}

/** One year's filing as compared. */
export interface ComparedFiling {
  /** What the reader calls the year: `제55기`, `FY 2025`. */
  period: string;
  /** Where its text came from: a file's name, a sample's, or pasted text. */
  source: string;
  segmented: Segmented;
}

export interface Comparison {
  prior: ComparedFiling;
  current: ComparedFiling;
  pairs: ComparedPair[];
  counts: Record<PairStatus, number>;
  /** How many pairs carry each signal. */
  radar: Record<RiskKind, number>;
}

/** One year's text, and what it is called. */
export interface FilingText {
  period: string;
  source: string;
  text: string;
}

const NO_CHANGES: SentenceChanges = { removed: [], added: [] };

/** What changed in a pair, every sentence of it: everything of the side it has, when it has only one. */
function changesOf(pair: Pair): SentenceChanges {
  if (pair.status === 'unchanged') return NO_CHANGES;
  return sentenceChanges(pair.prior?.body ?? '', pair.current?.body ?? '');
}

/**
 * A pair's heading written anew: its words, not its number alone, or its text unchanged. A
 * block (a paragraph, or the text before the first heading) has no heading: its label is its
 * first words, which changed with its text.
 */
function renamedOf(pair: Pair): Renamed | undefined {
  const { prior, current } = pair;
  if (!prior || !current || prior.kind === 'block' || current.kind === 'block') return undefined;
  if (normalLabel(prior.label) === normalLabel(current.label)) return undefined;
  return { from: prior.title, to: current.title };
}

/** The filings of two years compared; their texts as read and cleaned (read.ts). */
export function compareFilings(prior: FilingText, current: FilingText): Comparison {
  const before = segment(prior.text);
  const after = segment(current.text);
  const counts: Record<PairStatus, number> = { added: 0, removed: 0, modified: 0, unchanged: 0 };
  const radar = Object.fromEntries(RISK_KINDS.map((kind) => [kind, 0])) as Record<RiskKind, number>;
  const pairs = alignSections(before.sections, after.sections).map((pair): ComparedPair => {
    // Signals are read in every sentence that changed, though a pair keeps the first to show.
    const changes = changesOf(pair);
    const risks = risksOf(pair, changes);
    counts[pair.status] += 1;
    for (const risk of risks) radar[risk] += 1;
    const renamed = renamedOf(pair);
    return { ...pair, changes: keptToShow(changes), risks, ...(renamed ? { renamed } : {}) };
  });
  return {
    prior: { period: prior.period, source: prior.source, segmented: before },
    current: { period: current.period, source: current.source, segmented: after },
    pairs,
    counts,
    radar,
  };
}

/** Which pairs a list shows: the changes (the default), one status, or all. */
export type PairFilter = 'changes' | PairStatus | 'all';

/** The text a pair is searched in, in lower case: kept once made, as the pair is. */
const searched = new WeakMap<ComparedPair, string>();

function searchText(pair: ComparedPair): string {
  let text = searched.get(pair);
  if (text === undefined) {
    const sides = [pair.prior, pair.current].flatMap((side) =>
      side ? [side.title, side.body] : [],
    );
    text = sides.join('\n').toLowerCase();
    searched.set(pair, text);
  }
  return text;
}

/** Whether a pair is shown under `filter` and for `query` (its titles and text, any case). */
export function shows(pair: ComparedPair, filter: PairFilter, query: string): boolean {
  const kept =
    filter === 'all' ||
    (filter === 'changes' ? pair.status !== 'unchanged' : pair.status === filter);
  if (!kept) return false;
  const wanted = query.trim().toLowerCase();
  return wanted === '' || searchText(pair).includes(wanted);
}
