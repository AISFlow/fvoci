/**
 * The variable codebook: for each variable the label a table prints, its
 * unit, and its definition, as a paper's appendix ("Variable definitions")
 * gives them. A table names a variable by its label, the unit after it in
 * parentheses; the codebook itself exports as a table of its own.
 */
import { cell, type AcademicTable } from '../table/model.ts';

export interface CodebookEntry {
  variable: string;
  displayLabel: string;
  unit: string;
  definition: string;
}

export type Codebook = CodebookEntry[];

function entryFor(variable: string): CodebookEntry {
  return { variable, displayLabel: variable, unit: '', definition: '' };
}

/**
 * `codebook` kept for the variables still there, in their order, with an
 * entry made for each new one: what a new dataset with some of the same
 * columns keeps of the old codebook.
 */
export function mergeCodebook(codebook: Codebook, variables: readonly string[]): Codebook {
  const known = new Map(codebook.map((entry) => [entry.variable, entry]));
  return variables.map((variable) => known.get(variable) ?? entryFor(variable));
}

/** The label a table prints for `variable`: its display label, and its unit in parentheses. */
export function labelOf(codebook: Codebook, variable: string): string {
  const entry = codebook.find((each) => each.variable === variable);
  const label = entry?.displayLabel.trim() || variable;
  const unit = entry?.unit.trim();
  return unit ? `${label} (${unit})` : label;
}

/** The words of the codebook table, in the reader's language. */
export interface CodebookWords {
  caption: string;
  variable: string;
  label: string;
  unit: string;
  definition: string;
}

/** The codebook as a table: one row per variable. */
export function codebookTable(codebook: Codebook, words: CodebookWords): AcademicTable {
  return {
    caption: words.caption,
    head: [[words.variable, words.label, words.unit, words.definition].map((text) => cell(text))],
    body: codebook.map((entry) =>
      [entry.variable, entry.displayLabel, entry.unit, entry.definition].map((text) => cell(text)),
    ),
    align: ['left', 'left', 'left', 'left'],
    notes: [],
  };
}
