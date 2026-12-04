/**
 * The signals of accounting and audit risk a change carries, found by fixed
 * words in Korean and English, never guessed: going concern (`계속기업`,
 * `substantial doubt`), contingencies and commitments (`우발부채`, `소송`,
 * `litigation`), changes of accounting policies and estimates
 * (`회계정책의 변경`, `change in estimate`, `restatement`), key and critical
 * audit matters (a matter added, removed or reworded), and related parties
 * (`특수관계자`, `related party`).
 *
 * A section added or removed is read whole; a modified one, only in what
 * changed of it: its sentences taken out and written anew, and its title
 * when that changed. An unchanged section signals nothing.
 */
import type { Pair } from './align.ts';
import type { SentenceChanges } from './sentences.ts';

export type RiskKind =
  'going-concern' | 'contingency' | 'policy' | 'audit-matter' | 'related-party';

/** The kinds, in the order they are shown. */
export const RISK_KINDS: readonly RiskKind[] = [
  'going-concern',
  'contingency',
  'policy',
  'audit-matter',
  'related-party',
];

const WORDS: Record<RiskKind, RegExp> = {
  'going-concern':
    /계속\s*기업|존속\s*능력|going[\s-]+concern|substantial\s+doubt|ability\s+to\s+continue/i,
  contingency:
    /우발|소송|약정|지급\s*보증|담보\s*제공|피소|contingen|litigation|lawsuit|legal\s+proceeding|purchase\s+(?:obligations|commitments)|guarantee|indemnif/i,
  policy:
    /회계\s*정책의?\s*변경|회계\s*추정의?\s*변경|추정치의?\s*변경|재작성|소급\s*적용|새로운\s*기준서|기준서\s*(?:제\s*)?\d+\s*호?.{0,12}(?:도입|적용)|change\s+in\s+(?:accounting\s+)?(?:policy|policies|principle|estimates?)|changes\s+in\s+accounting|restate|newly\s+adopted|recently\s+adopted|adoption\s+of\s+(?:asu|ifrs|new)/i,
  'audit-matter': /핵심\s*감사\s*사항|key\s+audit\s+matters?|critical\s+audit\s+matters?/i,
  'related-party': /특수\s*관계|related[\s-]+part(?:y|ies)/i,
};

/** The text a pair is read in for signals. */
function readIn(pair: Pair, changes: SentenceChanges): string {
  if (pair.status === 'added') return `${pair.current?.title ?? ''}\n${pair.current?.body ?? ''}`;
  if (pair.status === 'removed') return `${pair.prior?.title ?? ''}\n${pair.prior?.body ?? ''}`;
  const titles =
    pair.prior?.label === pair.current?.label ? [] : [pair.prior?.title, pair.current?.title];
  return [...titles, ...changes.removed, ...changes.added].join('\n');
}

/** The signals of risk a pair carries, in `RISK_KINDS`'s order. */
export function risksOf(pair: Pair, changes: SentenceChanges): RiskKind[] {
  if (pair.status === 'unchanged') return [];
  const text = readIn(pair, changes);
  const kind = (pair.current ?? pair.prior)?.kind;
  const matter = kind === 'kam' || kind === 'cam';
  return RISK_KINDS.filter((risk) => (risk === 'audit-matter' && matter) || WORDS[risk].test(text));
}
