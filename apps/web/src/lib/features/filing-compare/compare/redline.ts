/**
 * The redline of a section: its text as the prior year had it and as the
 * current year has it, in pieces kept, taken out, or written anew. The
 * paragraphs are compared first; then each stretch of paragraphs that
 * changed is compared word by word, or sentence by sentence (Myers's
 * difference, `diffSequence`). All of it spends one budget of steps
 * (`REDLINE_STEPS`), so that a section of any size is compared in a moment:
 * a stretch longer than `MAX_TOKENS`, or one that the budget did not cover,
 * is shown as its paragraphs taken out and written anew (`fellBack`), never
 * by holding the page.
 *
 * Paragraphs that differ in their spaces alone are shared, each year's
 * text kept with them (`was`), so that each side of the redline is that
 * year's text, character for character; a tab, which parts the cells of a
 * table, is no space here (a row whose cells moved has changed). A space
 * alone between two changes goes with them (a tab stays), so that a
 * sentence rewritten reads as one taken out and one written, not as words
 * cut by unchanged spaces.
 */
import { DiffBudget, diffSequence, type DiffRun } from '$lib/logic/sequence-diff.ts';

import { squashCells } from '../parse/clean.ts';

export type RedlineLevel = 'word' | 'sentence';
export type PieceStep = 'same' | 'removed' | 'added';

export interface Piece {
  step: PieceStep;
  /** The text; of shared text, as the current year writes it. */
  text: string;
  /** Of shared text, as the prior year writes it, where its spaces differ. */
  was?: string;
}

export interface Redline {
  pieces: Piece[];
  /** Some stretch was too large to compare finely, and is shown by whole paragraphs. */
  fellBack: boolean;
}

/** The steps of the search one redline may take: well under a second on a phone. */
export const REDLINE_STEPS = 4_000_000;
/** The most words or sentences of one side of a stretch compared finely. */
export const MAX_TOKENS = 40_000;

/** A number with its separators (`38,500`, `1,284.6`) is one word. */
const WORDS = /\p{N}+(?:[.,]\p{N}+)*|[\p{L}\p{N}]+|\s+|[^\p{L}\p{N}\s]/gu;
/**
 * A sentence runs to its marks (`.`, `!`, `?`, `。`) where a space or the end follows them, or to
 * its line's end. A run of marks is passed whole, never tried from each of its marks: a long run
 * not followed by a space would take its square.
 */
const SENTENCES = /\S(?:[^\n.!?。]|[.!?。]+(?![.!?。\s]|$))*(?:[.!?。]+(?=\s|$))?|\s+/gu;
const HAS_LETTER = /[\p{L}\p{N}]/u;

/** The words (with the spaces and marks between them) or the sentences of a text. */
export function tokensOf(text: string, level: RedlineLevel): string[] {
  return text.match(level === 'word' ? WORDS : SENTENCES) ?? [];
}

/** Collects pieces, a piece joined to the one before when it is of the same step. */
class Pieces {
  readonly list: Piece[] = [];

  /** Adds text; of shared text, `was` is the prior year's where it differs. */
  push(step: PieceStep, text: string, was = text): void {
    if (text === '' && was === '') return;
    const last = this.list.at(-1);
    if (last?.step === step) {
      const before = last.was ?? last.text;
      last.text += text;
      if (last.was !== undefined || was !== text) last.was = before + was;
    } else {
      this.list.push(was === text ? { step, text } : { step, text, was });
    }
  }
}

/** Whether `runs` say a middle went and came whole although its two sides share a word: the search gave up. */
function gaveUp(runs: readonly DiffRun[], a: readonly string[], b: readonly string[]): boolean {
  const changed = runs.filter((run) => run.step !== 'same');
  const [gone, come] = changed;
  if (changed.length !== 2 || gone?.step !== 'removed' || come?.step !== 'added') return false;
  if (runs.indexOf(come) !== runs.indexOf(gone) + 1) return false;
  const words = new Set(
    a.slice(gone.from, gone.from + gone.length).filter((token) => HAS_LETTER.test(token)),
  );
  return b.slice(come.to, come.to + come.length).some((token) => words.has(token));
}

/** A stretch that changed, compared finely into `out`; false when it could not be. */
function refine(
  gone: string,
  come: string,
  level: RedlineLevel,
  budget: DiffBudget,
  out: Pieces,
): boolean {
  const a = tokensOf(gone, level);
  const b = tokensOf(come, level);
  if (a.length > MAX_TOKENS || b.length > MAX_TOKENS) return false;
  const runs = diffSequence(a, b, budget);
  if (gaveUp(runs, a, b)) return false;
  for (const run of runs) {
    const tokens =
      run.step === 'removed'
        ? a.slice(run.from, run.from + run.length)
        : b.slice(run.to, run.to + run.length);
    out.push(run.step, tokens.join(''));
  }
  return true;
}

/**
 * The pieces with each stretch of changes as what was taken out, then what
 * was written: a piece of spaces alone between two changes goes to both.
 */
function spacesWithChanges(pieces: readonly Piece[]): Piece[] {
  const out = new Pieces();
  let gone = '';
  let come = '';
  const flush = (): void => {
    out.push('removed', gone);
    out.push('added', come);
    gone = '';
    come = '';
  };
  pieces.forEach((piece, at) => {
    const before = pieces[at - 1];
    const after = pieces[at + 1];
    const between =
      before !== undefined &&
      after !== undefined &&
      before.step !== 'same' &&
      after.step !== 'same';
    if (piece.step === 'removed') gone += piece.text;
    else if (piece.step === 'added') come += piece.text;
    else if (between && /^ +$/.test(piece.text) && /^ +$/.test(piece.was ?? ' ')) {
      gone += piece.was ?? piece.text;
      come += piece.text;
    } else {
      flush();
      out.push('same', piece.text, piece.was);
    }
  });
  flush();
  return out.list;
}

/** A text's paragraphs, each with the line's end that follows it. */
function paragraphsOf(text: string): string[] {
  const lines = text.split('\n');
  return lines.map((line, at) => (at < lines.length - 1 ? `${line}\n` : line));
}

/** The redline of `prior` against `current`, compared finely by `level`. */
export function redline(
  prior: string,
  current: string,
  level: RedlineLevel,
  steps = REDLINE_STEPS,
): Redline {
  const budget = new DiffBudget(steps);
  const a = paragraphsOf(prior);
  const b = paragraphsOf(current);
  const runs = diffSequence(a.map(squashCells), b.map(squashCells), budget);
  const out = new Pieces();
  let fellBack = false;
  for (let at = 0; at < runs.length; at += 1) {
    const run = runs[at];
    if (!run) continue;
    const next = runs[at + 1];
    if (run.step === 'same') {
      // Paragraphs alike but for their spaces: each year's own text is kept.
      const was = a.slice(run.from, run.from + run.length).join('');
      out.push('same', b.slice(run.to, run.to + run.length).join(''), was);
    } else if (run.step === 'removed' && next?.step === 'added') {
      const gone = a.slice(run.from, run.from + run.length).join('');
      const come = b.slice(next.to, next.to + next.length).join('');
      if (!refine(gone, come, level, budget, out)) {
        fellBack = true;
        out.push('removed', gone);
        out.push('added', come);
      }
      at += 1;
    } else if (run.step === 'removed') {
      out.push('removed', a.slice(run.from, run.from + run.length).join(''));
    } else {
      out.push('added', b.slice(run.to, run.to + run.length).join(''));
    }
  }
  return { pieces: spacesWithChanges(out.list), fellBack: fellBack || budget.spent };
}
