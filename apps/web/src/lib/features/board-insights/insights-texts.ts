/**
 * The words and numbers the insights show, shared by the dialog and the
 * Markdown report so that both say the same: the reader's locale formats
 * every number (`Intl.NumberFormat`), and a number that is not there (the
 * mean of no values) is a dash.
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import { isGone, userDisplayName, type UserNames } from '$lib/logic/users.ts';

import type { HorizonId, InsightsNames, Kpis } from './insights-math.ts';

/** How the insights write a count, a share, and any other number. */
export interface Formats {
  count: (value: number) => string;
  percent: (ratio: number) => string;
  number: (value: number) => string;
}

const DASH = '—';

/** The formats of `locale`; a number that is not finite is a dash, but for an infinite sum. */
export function formatsOf(locale: string): Formats {
  const count = new Intl.NumberFormat(locale, { maximumFractionDigits: 0 });
  const percent = new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: 1 });
  const number = new Intl.NumberFormat(locale, { maximumFractionDigits: 2 });
  return {
    count: (value) => (Number.isFinite(value) ? count.format(value) : DASH),
    percent: (ratio) => (Number.isFinite(ratio) ? percent.format(ratio) : DASH),
    number: (value) => (Number.isNaN(value) ? DASH : number.format(value)),
  };
}

/**
 * The words for what has no name of its own, and a person as a person
 * property shows them (`userOf` finds them among the users the reader
 * knows): by their name, as deleted where the account is gone, as unknown
 * where the reader does not know them (the reader of a public link).
 */
export function namesOf(userOf: (userId: string) => UserNames | undefined): InsightsNames {
  return {
    person: (userId) => {
      const user = userOf(userId);
      if (!user) return m['centerPanel.unknown-user']();
      return isGone(user) ? m.people_deleted_user() : userDisplayName(user);
    },
    noValue: m.insights_no_value(),
    unassigned: m.insights_unassigned(),
    checked: m.insights_checked(),
    unchecked: m.insights_unchecked(),
  };
}

/** The name of a part of the deadlines' horizon. */
export function horizonLabel(id: HorizonId): string {
  switch (id) {
    case 'overdue':
      return m.insights_horizon_overdue();
    case 'today':
      return m.insights_horizon_today();
    case 'thisWeek':
      return m.insights_horizon_this_week();
    case 'next30':
      return m.insights_horizon_next30();
    case 'later':
      return m.insights_horizon_later();
    case 'noDate':
      return m.insights_horizon_no_date();
  }
}

/** One headline count as it is shown: its name, its value, and what it is of. */
export interface KpiTile {
  key: 'total' | 'completed' | 'overdue' | 'unassigned' | 'subcards' | 'checklist';
  label: string;
  value: string;
  detail?: string | undefined;
}

/** The headline counts the board has, in order; none it cannot count. */
export function kpiTiles(kpis: Kpis, format: Formats): KpiTile[] {
  const of = (part: number, whole: number): string =>
    m.insights_kpi_of({ part: format.count(part), whole: format.count(whole) });
  const tiles: KpiTile[] = [
    { key: 'total', label: m.insights_kpi_total(), value: format.count(kpis.total) },
  ];
  if (kpis.completed) {
    tiles.push({
      key: 'completed',
      label: m.insights_kpi_completed(),
      value: format.percent(kpis.completed.ratio),
      detail: of(kpis.completed.count, kpis.total),
    });
  }
  if (kpis.overdue !== undefined) {
    tiles.push({
      key: 'overdue',
      label: m.insights_kpi_overdue(),
      value: format.count(kpis.overdue),
    });
  }
  if (kpis.unassigned !== undefined) {
    tiles.push({
      key: 'unassigned',
      label: m.insights_kpi_unassigned(),
      value: format.count(kpis.unassigned),
    });
  }
  if (kpis.subcards) {
    const { total, done } = kpis.subcards;
    tiles.push(
      done === undefined
        ? { key: 'subcards', label: m.insights_kpi_subcards_count(), value: format.count(total) }
        : {
            key: 'subcards',
            label: m.insights_kpi_subcards(),
            value: format.percent(done / total),
            detail: of(done, total),
          },
    );
  }
  if (kpis.checklist) {
    const { total, done } = kpis.checklist;
    tiles.push({
      key: 'checklist',
      label: m.insights_kpi_checklist(),
      value: format.percent(done / total),
      detail: of(done, total),
    });
  }
  return tiles;
}
