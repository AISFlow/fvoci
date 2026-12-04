/**
 * The studio's words for what a comparison finds, in the reader's language:
 * the statuses of a pair, the signals of risk, and the words of a report
 * (report/model.ts). Read anew each time, so that they follow the language.
 */
import { m } from '$lib/i18n/paraglide/messages.js';

import type { PairStatus } from './compare/align.ts';
import type { RiskKind } from './compare/risk.ts';
import type { ReportWords } from './report/model.ts';

export const statusWords = (): Record<PairStatus, string> => ({
  added: m.filing_status_added(),
  removed: m.filing_status_removed(),
  modified: m.filing_status_modified(),
  unchanged: m.filing_status_unchanged(),
});

export const riskWords = (): Record<RiskKind, string> => ({
  'going-concern': m.filing_risk_going_concern(),
  contingency: m.filing_risk_contingency(),
  policy: m.filing_risk_policy(),
  'audit-matter': m.filing_risk_audit_matter(),
  'related-party': m.filing_risk_related_party(),
});

/** The words of a report, in the reader's language now. */
export function reportWords(): ReportWords {
  return {
    title: m.filing_report_title,
    sources: m.filing_report_sources,
    counts: (counts) => m.filing_report_counts(counts),
    radar: (signals) => m.filing_report_radar({ signals }),
    verify: m.filing_report_verify(),
    status: statusWords(),
    risk: riskWords(),
    preamble: m.filing_preamble(),
    headings: {
      matrix: m.filing_report_matrix(),
      callouts: m.filing_report_callouts(),
      figures: m.filing_report_figures(),
    },
    matrix: {
      section: m.filing_column_section(),
      status: m.filing_column_status(),
      shift: m.filing_column_shift(),
      signals: m.filing_column_signals(),
    },
    figures: {
      section: m.filing_column_section(),
      item: m.filing_column_item(),
      change: m.filing_column_change(),
      percent: m.filing_column_percent(),
    },
    renamed: m.filing_heading_changed(),
    points: m.filing_points(),
    unchangedLeftOut: (count) => m.filing_report_unchanged_left_out({ count }),
    more: (count) => m.filing_report_more({ count }),
  };
}
