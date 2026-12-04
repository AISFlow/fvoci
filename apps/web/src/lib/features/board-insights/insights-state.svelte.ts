/**
 * What the insights dialog shows, and what the reader chose of it: which
 * cards are counted (all of the board's, or the ones the view shows), the
 * property they are counted by, the chart, the person, status, date and
 * number properties, and the part whose cards are listed.
 *
 * A choice names a property by its identifier; a property that is gone, or
 * none chosen, gives way to the default, so that a board changed while the
 * dialog is open never leaves it pointing at nothing. The part whose cards
 * are listed is looked up again in what is counted now: the list follows
 * the cards as they change, and closes when its part is gone (one status of
 * a person's bar too, rather than widening to the whole bar).
 */
import { statusPropertyOf } from '$lib/logic/card-hierarchy.ts';
import type { FilterClause, PropertyTemplate } from '$lib/logic/wire.ts';

import {
  FOLDED_KEY,
  foldParts,
  heldBy,
  SERIES_COLORS,
  type BarInput,
  type DonutPart,
  type LegendItem,
} from './insights-chart.ts';
import {
  defaultGrouping,
  distributionOf,
  doneByRuleOf,
  duePropertyOf,
  horizonFor,
  isGroupable,
  isPeople,
  kpisOf,
  workloadOf,
  workloadStatuses,
  type Bucket,
  type Horizon,
  type InsightsBoard,
  type InsightsCard,
  type InsightsClock,
  type InsightsNames,
} from './insights-math.ts';
import { cardStats, statsByBucket } from './insights-stats.ts';
import { horizonLabel } from './insights-texts.ts';

export type Scope = 'all' | 'view';
export type ChartKind = 'bar' | 'donut';
export type SectionId = 'distribution' | 'workload' | 'deadlines';

/** What the insights are counted from. */
export interface InsightsSource {
  board: InsightsBoard;
  allCards: readonly InsightsCard[];
  viewCards: readonly InsightsCard[];
  viewGroupBy: string | undefined;
  clock: InsightsClock;
  names: InsightsNames;
  /** Every card of the board: a card whose parent is one of them is a sub-card. */
  parents: ReadonlySet<string>;
  /** The name of the part a donut folds the smallest into. */
  other: string;
}

/** The part whose cards are listed: a row, or one part (`part`) of a stacked row. */
export interface Selection {
  section: SectionId;
  key: string;
  part?: string | undefined;
  /** Pressed on the donut: `key` is then a donut part's (`DonutPart`), not a bucket's. */
  donut?: boolean | undefined;
}

/** The cards of the part listed, and the conditions that narrow a view to them, where there are. */
export interface Drill {
  selection: Selection;
  label: string;
  cardIds: string[];
  filters: FilterClause[];
}

/** A bar of one part per bucket. */
const bucketBars = (buckets: readonly Bucket[]): BarInput[] =>
  buckets.map((bucket) => ({
    key: bucket.key,
    label: bucket.label,
    parts: [
      { key: bucket.key, label: bucket.label, count: bucket.cardIds.length, color: bucket.color },
    ],
  }));

/** The bars of the deadlines, named. */
const horizonBars = (horizon: Horizon): BarInput[] =>
  bucketBars(horizon.buckets.map((bucket) => ({ ...bucket, label: horizonLabel(bucket.key) })));

const byId = <T extends { id: string }>(list: readonly T[], id: string | undefined) =>
  id === undefined ? undefined : list.find((item) => item.id === id);

/** The parts of a donut: the largest seven and "Other"; people in distinct colours. */
function donutParts(buckets: readonly Bucket[], people: boolean, other: string): DonutPart[] {
  const parts = buckets.map((bucket, at) => ({
    key: bucket.key,
    label: bucket.label,
    count: bucket.cardIds.length,
    color: people && bucket.key !== '' ? (SERIES_COLORS[at] ?? 'input-border') : bucket.color,
  }));
  return foldParts(parts, SERIES_COLORS.length, other);
}

export class InsightsState {
  scope = $state<Scope>('view');
  chart = $state<ChartKind>('bar');
  groupId = $state<string | undefined>(undefined);
  personId = $state<string | undefined>(undefined);
  /** The status the workload is split by; '' for none. */
  statusId = $state<string | undefined>(undefined);
  dateId = $state<string | undefined>(undefined);
  numberId = $state<string | undefined>(undefined);
  selection = $state.raw<Selection | undefined>(undefined);

  readonly #source: () => InsightsSource;

  constructor(source: () => InsightsSource) {
    this.#source = source;
  }

  readonly source = $derived.by(() => this.#source());
  readonly properties = $derived(this.source.board.properties);
  readonly cards = $derived(this.scope === 'all' ? this.source.allCards : this.source.viewCards);
  readonly kpis = $derived(
    kpisOf(this.cards, this.source.board, this.source.clock, this.source.parents),
  );

  readonly groupable = $derived(this.properties.filter(isGroupable));
  readonly grouping = $derived(
    byId(this.groupable, this.groupId) ?? defaultGrouping(this.properties, this.source.viewGroupBy),
  );
  readonly distribution = $derived(
    this.grouping && distributionOf(this.cards, this.grouping, this.source.names),
  );
  /** A donut is drawn only of parts that make a whole. */
  readonly donut = $derived(this.chart === 'donut' && this.distribution?.multi === false);
  readonly donutParts = $derived<DonutPart[]>(
    this.distribution
      ? donutParts(
          this.distribution.buckets,
          isPeople(this.distribution.property),
          this.source.other,
        )
      : [],
  );

  readonly people = $derived(this.properties.filter(isPeople));
  readonly person = $derived(byId(this.people, this.personId) ?? this.people[0]);
  readonly statuses = $derived(this.properties.filter((property) => property.type === 'select'));
  readonly status = $derived.by((): PropertyTemplate | undefined => {
    if (this.statusId === '') return undefined;
    const board = statusPropertyOf(this.properties);
    const fallback = board?.type === 'select' ? board : this.statuses[0];
    return byId(this.statuses, this.statusId) ?? fallback;
  });
  readonly workload = $derived(
    this.person && workloadOf(this.cards, this.person, this.status, this.source.names),
  );

  readonly workloadBars = $derived<BarInput[]>(
    this.workload?.rows.map((row) => ({
      key: row.key,
      label: row.label,
      parts: row.segments.map((segment) => ({
        key: segment.key,
        label: segment.label,
        count: segment.cardIds.length,
        color: segment.color,
      })),
    })) ?? [],
  );
  /** The statuses the workload's bars are split into, in the status property's order. */
  readonly workloadLegend = $derived<LegendItem[]>(
    this.workload ? workloadStatuses(this.workload) : [],
  );

  readonly dates = $derived(this.properties.filter((property) => property.type === 'date'));
  readonly date = $derived(byId(this.dates, this.dateId) ?? duePropertyOf(this.source.board));
  readonly horizon = $derived(
    this.date &&
      horizonFor(this.cards, this.date, doneByRuleOf(this.source.board), this.source.clock),
  );

  readonly horizonBars = $derived(this.horizon ? horizonBars(this.horizon) : []);
  readonly distributionBars = $derived(
    this.distribution ? bucketBars(this.distribution.buckets) : [],
  );

  readonly numberProperties = $derived(
    this.properties.filter((property) => property.type === 'number'),
  );
  readonly number = $derived(
    byId(this.numberProperties, this.numberId) ?? this.numberProperties[0],
  );
  readonly numbers = $derived(
    this.number && {
      name: this.number.name,
      overall: cardStats(this.cards, this.number.id),
      lines: this.distribution
        ? statsByBucket(this.cards, this.number.id, this.distribution.buckets)
        : [],
    },
  );

  /** The part listed, as it is counted now; none where it is gone. */
  readonly drill = $derived.by((): Drill | undefined => {
    const selection = this.selection;
    if (!selection) return undefined;
    if (selection.section === 'distribution') return this.#distributionDrill(selection);
    if (selection.section === 'workload') return this.#workloadDrill(selection);
    const bucket = this.horizon?.buckets.find((one) => one.key === selection.key);
    return (
      bucket && { selection, label: horizonLabel(bucket.key), cardIds: bucket.cardIds, filters: [] }
    );
  });

  #distributionDrill(selection: Selection): Drill | undefined {
    const buckets = this.distribution?.buckets ?? [];
    // A key of the donut's is never looked up among the bars', nor one of the bars' there.
    if (Boolean(selection.donut) !== this.donut) return undefined;
    if (!selection.donut) {
      const bucket = buckets.find((one) => one.key === selection.key);
      if (!bucket) return undefined;
      const filters = bucket.filter ? [bucket.filter] : [];
      return { selection, label: bucket.label, cardIds: bucket.cardIds, filters };
    }
    const part = this.donutParts.find((one) => one.key === selection.key);
    if (!part) return undefined;
    const parts = heldBy(part, buckets);
    // A donut is drawn of parts that make a whole: no card is in two of them.
    const cardIds = parts.flatMap((one) => one.cardIds);
    const kept = part.key === FOLDED_KEY ? undefined : parts[0]?.filter;
    return { selection, label: part.label, cardIds, filters: kept ? [kept] : [] };
  }

  #workloadDrill(selection: Selection): Drill | undefined {
    const row = this.workload?.rows.find((one) => one.key === selection.key);
    if (!row) return undefined;
    const rowFilters = row.filter ? [row.filter] : [];
    if (selection.part === undefined) {
      return { selection, label: row.label, cardIds: row.cardIds, filters: rowFilters };
    }
    const part = row.segments.find((one) => one.key === selection.part);
    if (!part) return undefined;
    return {
      selection,
      label: `${row.label} · ${part.label}`,
      cardIds: part.cardIds,
      // Where either part has no filter that matches its cards exactly, the view is not narrowed.
      filters: row.filter && part.filter ? [row.filter, part.filter] : [],
    };
  }

  /** Lists the cards of a part; the part listed already, pressed again, closes its list. */
  choose(section: SectionId, key: string, part?: string): void {
    const now = this.selection;
    const donut = section === 'distribution' && this.donut;
    const same =
      now?.section === section &&
      now.key === key &&
      now.part === part &&
      Boolean(now.donut) === donut;
    this.selection = same ? undefined : { section, key, part, donut };
  }
}
