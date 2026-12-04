/**
 * Descriptive statistics (기술통계량), the first table of every empirical
 * paper: per variable the number of present observations, the mean, the
 * sample standard deviation, the minimum, the quartiles and the maximum.
 */
import { mean, present, quantileSorted, sorted, standardDeviation, type Cell } from './numeric.ts';

export interface Descriptive {
  n: number;
  mean: number;
  sd: number;
  min: number;
  p25: number;
  median: number;
  p75: number;
  max: number;
}

/** The descriptive statistics of a column; NaN where a statistic needs more values than there are. */
export function describe(values: readonly Cell[]): Descriptive {
  const ascending = sorted(present(values));
  return {
    n: ascending.length,
    mean: mean(ascending),
    sd: standardDeviation(ascending),
    min: ascending[0] ?? Number.NaN,
    p25: quantileSorted(ascending, 0.25),
    median: quantileSorted(ascending, 0.5),
    p75: quantileSorted(ascending, 0.75),
    max: ascending.at(-1) ?? Number.NaN,
  };
}
