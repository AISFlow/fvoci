/**
 * The example dataset the studio offers before the reader has one of their
 * own: 48 firm-years of made-up accounting data (return on assets, size,
 * leverage, sales growth, a loss indicator), with an industry and a year to
 * absorb, one missing value and one outlier. Generated, not sampled: the
 * same numbers every time.
 */

const INDUSTRIES = ['Manufacturing', 'Retail', 'Technology'];
const YEARS = [2021, 2022, 2023, 2024];

/** A number between −1 and 1 that depends only on `seed`. */
const wave = (seed: number): number =>
  Math.sin(seed * 12.9898) * 0.5 + Math.cos(seed * 4.1414) * 0.5;

export function exampleCsv(): string {
  const rows = ['firm,year,industry,roa,size,lev,growth,loss'];
  for (let firm = 0; firm < 12; firm += 1) {
    for (const [index, year] of YEARS.entries()) {
      const seed = firm * 10 + index;
      const size = 8 + firm * 0.35 + index * 0.1 + wave(seed) * 0.4;
      const lev = 0.25 + wave(seed + 3) * 0.15 + (firm % 3) * 0.05;
      const growth = 0.05 + wave(seed + 7) * 0.12;
      let roa = 0.02 + 0.006 * size - 0.08 * lev + 0.1 * growth + wave(seed + 11) * 0.02;
      if (firm === 5 && index === 2) roa = 0.62;
      const loss = roa < 0 ? 1 : 0;
      const cells = [
        `F${String(firm + 1).padStart(2, '0')}`,
        String(year),
        INDUSTRIES[firm % INDUSTRIES.length] ?? '',
        roa.toFixed(4),
        size.toFixed(3),
        firm === 7 && index === 1 ? 'NA' : lev.toFixed(3),
        growth.toFixed(3),
        String(loss),
      ];
      rows.push(cells.join(','));
    }
  }
  return rows.join('\n');
}
