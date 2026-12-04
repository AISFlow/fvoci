/**
 * The built-in pairs of filings, one click each: a DART auditor's report
 * with its notes (Korean) and parts of a 10-K (English), both of companies
 * that do not exist.
 */
import { DART_CURRENT, DART_PRIOR } from './dart.ts';
import { SEC_CURRENT, SEC_PRIOR } from './sec.ts';

export type SampleKind = 'dart' | 'sec';

export interface Sample {
  prior: { period: string; source: string; text: string };
  current: { period: string; source: string; text: string };
}

export const SAMPLES: Record<SampleKind, Sample> = {
  dart: {
    prior: { period: '제55기', source: '예시제조 감사보고서 (제55기)', text: DART_PRIOR },
    current: { period: '제56기', source: '예시제조 감사보고서 (제56기)', text: DART_CURRENT },
  },
  sec: {
    prior: { period: 'FY 2025', source: 'Example Holdings 10-K (FY 2025)', text: SEC_PRIOR },
    current: { period: 'FY 2026', source: 'Example Holdings 10-K (FY 2026)', text: SEC_CURRENT },
  },
};
