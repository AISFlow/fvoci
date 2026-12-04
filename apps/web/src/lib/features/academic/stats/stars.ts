/**
 * Significance stars of two-tailed p-values, as empirical business and
 * accounting journals print them: *** p < 0.01, ** p < 0.05, * p < 0.10.
 */

export const STAR_LEVELS = [
  { stars: '***', below: 0.01 },
  { stars: '**', below: 0.05 },
  { stars: '*', below: 0.1 },
] as const;

/** The stars of `p`; none for a p-value that is not significant or not a number. */
export function starsOf(p: number): string {
  if (Number.isNaN(p)) return '';
  return STAR_LEVELS.find((level) => p < level.below)?.stars ?? '';
}
