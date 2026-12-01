/**
 * What a spreadsheet would run as a formula, as the export guards it: the cells
 * of the shared vectors (`contracts/csv-vectors.json`), which the server's
 * `board.csv` (`fvoci_model::csv_cell`) gives too, byte for byte.
 */
import { readFileSync } from 'node:fs';
import path from 'node:path';

import { describe, expect, it } from 'vitest';

import { csvCell, guardedText } from '$lib/logic/csv.ts';

const CONTRACTS = path.resolve(import.meta.dirname, '../../../../contracts');

interface CsvVector {
  readonly note: string;
  readonly text: string;
  readonly cell: string;
}

const vectors = (
  JSON.parse(readFileSync(path.join(CONTRACTS, 'csv-vectors.json'), 'utf8')) as {
    cases: CsvVector[];
  }
).cases;

describe('a CSV cell a spreadsheet would read as a formula', () => {
  it('is found in the shared vectors', () => {
    expect(vectors.length).toBeGreaterThanOrEqual(40);
  });

  it.each(vectors)('$note: $text', ({ text, cell }) => {
    expect(guardedText(text)).toBe(cell);
  });

  it('is quoted after it is guarded', () => {
    expect(csvCell('=1+"1"')).toBe(`"'=1+""1"""`);
    expect(csvCell('plain')).toBe('"plain"');
    expect(csvCell('')).toBe('');
    expect(csvCell(-5)).toBe('-5');
  });
});
