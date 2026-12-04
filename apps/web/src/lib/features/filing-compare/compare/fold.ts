/**
 * A redline as it is shown: a long run of text the two years share is
 * folded to its first and last lines of context with how much was left out
 * between, so that the changes, not pages of what stayed, fill the view.
 * Each side of a redline shown side by side is folded on its own.
 */
import type { Piece } from './redline.ts';

export type Shown = Piece | { step: 'folded'; count: number };

/** Characters kept on either side of a fold. */
export const FOLD_CONTEXT = 160;

/** A run of shared text longer than this is folded. */
export const FOLD_OVER = 3 * FOLD_CONTEXT;

/**
 * `pieces` with each shared run longer than `over` cut to `context`
 * characters at each end that touches a change (the start of the first run
 * and the end of the last touch none), at a space where one is near.
 */
export function foldPieces(
  pieces: readonly Piece[],
  context = FOLD_CONTEXT,
  over = 3 * context,
): Shown[] {
  const shown: Shown[] = [];
  pieces.forEach((piece, at) => {
    if (piece.step !== 'same' || piece.text.length <= over) {
      shown.push(piece);
      return;
    }
    const head = at === 0 ? 0 : context;
    const tail = at === pieces.length - 1 ? 0 : context;
    const start = head === 0 ? 0 : cutAt(piece.text, head, 1);
    const end = tail === 0 ? piece.text.length : cutAt(piece.text, piece.text.length - tail, -1);
    if (start > 0) shown.push({ step: 'same', text: piece.text.slice(0, start) });
    shown.push({ step: 'folded', count: end - start });
    if (end < piece.text.length) shown.push({ step: 'same', text: piece.text.slice(end) });
  });
  return shown;
}

/** Where to cut `text` near `at`: after a space within 24 characters going `way`, or at `at`. */
function cutAt(text: string, at: number, way: 1 | -1): number {
  for (let step = 0; step < 24; step += 1) {
    const place = at + step * way;
    if (place <= 0 || place >= text.length) break;
    if (/\s/.test(text[place - 1] ?? '')) return place;
  }
  return at;
}

/**
 * One side of a redline: the prior year's text (what was taken out among
 * it) or the current year's (what was written), shared text as that year
 * writes it.
 */
export function sideOf(pieces: readonly Piece[], side: 'prior' | 'current'): Piece[] {
  const other = side === 'prior' ? 'added' : 'removed';
  return pieces.flatMap((piece): Piece[] => {
    if (piece.step === other) return [];
    if (piece.step === 'same' && side === 'prior' && piece.was !== undefined) {
      return [{ step: 'same', text: piece.was }];
    }
    return [{ step: piece.step, text: piece.text }];
  });
}
