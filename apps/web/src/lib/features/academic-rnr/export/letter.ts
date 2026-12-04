/**
 * The response letter as the four files write it: its particulars (the
 * journal, the manuscript, the round, an opening note), then the items
 * under their sources' headings in the letter's order (coverage.ts), each
 * with the referee's comment, the response and the change made to the
 * manuscript, and where. Its words are those of the letter's language,
 * which may differ from the screen's: a Korean journal is answered in
 * Korean, an international one in English.
 */
import {
  RNR_SOURCES,
  reviewerNumber,
  type RnrSeverity,
  type RnrSource,
} from '$lib/logic/rnr-schema.ts';

/** The headings of a letter's sources in one language: "Reviewer 4" of `reviewer` "Reviewer". */
function sourceNames(
  editor: string,
  associate: string,
  reviewer: string,
  other: string,
): Record<RnrSource | 'other', string> {
  const named = RNR_SOURCES.map((source): [RnrSource, string] => {
    if (source === 'editor') return [source, editor];
    if (source === 'associate') return [source, associate];
    return [source, `${reviewer} ${String(reviewerNumber(source))}`];
  });
  return { ...(Object.fromEntries(named) as Record<RnrSource, string>), other };
}

import type { RnrEntry } from '../coverage.ts';

export type LetterLanguage = 'en' | 'ko';

/** The rounds a letter can answer: the first revision to the fourth. */
export const ROUNDS = [1, 2, 3, 4] as const;
export type Round = (typeof ROUNDS)[number];

export interface LetterMeta {
  journal: string;
  manuscriptId: string;
  manuscriptTitle: string;
  round: Round;
  /** A note to open the letter with: its paragraphs apart by a blank line. */
  opening: string;
  language: LetterLanguage;
}

export interface LetterWords {
  title: string;
  journal: string;
  manuscript: string;
  round: string;
  rounds: Record<Round, string>;
  comment: string;
  response: string;
  changes: string;
  location: string;
  /** What stands where no response is written yet. */
  noResponse: string;
  /** In place of the response of a card whose body was not read: unknown, not unwritten. */
  notRead: string;
  sources: Record<RnrSource | 'other', string>;
  severities: Record<RnrSeverity, string>;
  /** The three columns of the Hangul summary table. */
  columns: readonly [string, string, string];
}

export const LETTER_WORDS: Record<LetterLanguage, LetterWords> = {
  en: {
    title: 'Response to Reviewers',
    journal: 'Journal',
    manuscript: 'Manuscript',
    round: 'Round',
    rounds: { 1: '1st Revision', 2: '2nd Revision', 3: '3rd Revision', 4: '4th Revision' },
    comment: 'Comment',
    response: 'Response',
    changes: 'Changes in the manuscript',
    location: 'Location in the manuscript',
    noResponse: '(Response to be written.)',
    notRead: '(Response not read.)',
    sources: sourceNames('Editor', 'Associate Editor', 'Reviewer', 'Other Comments'),
    severities: { major: 'Major', minor: 'Minor', editorial: 'Editorial' },
    columns: ['Item · Reviewer comment', 'Revision and response', 'Location in the manuscript'],
  },
  ko: {
    title: '심사의견에 대한 답변서',
    journal: '학술지',
    manuscript: '논문',
    round: '수정 차수',
    rounds: { 1: '1차 수정', 2: '2차 수정', 3: '3차 수정', 4: '4차 수정' },
    comment: '심사 의견',
    response: '답변',
    changes: '원고 수정 내용',
    location: '원고 반영 위치',
    noResponse: '(답변 작성 예정)',
    notRead: '(답변을 읽지 못함)',
    sources: sourceNames('편집위원장', '담당 편집위원', '심사위원', '기타 의견'),
    severities: { major: '주요', minor: '경미', editorial: '편집' },
    columns: ['항목·심사자 의견', '수정 및 답변 내용', '원고 반영 위치'],
  },
};

export interface LetterItem {
  code: string;
  title: string;
  /** Its severity in the letter's words; empty when the card has none. */
  severity: string;
  comment: string;
  response: string;
  /** What the letter says where `response` is empty: not written, or not read. */
  unanswered: string;
  changes: string;
  location: string;
}

export interface LetterGroup {
  heading: string;
  items: LetterItem[];
}

export interface Letter {
  meta: LetterMeta;
  words: LetterWords;
  groups: LetterGroup[];
}

/** The letter of `entries` (in the letter's order already), with `meta`. */
export function letterOf(entries: readonly RnrEntry[], meta: LetterMeta): Letter {
  const words = LETTER_WORDS[meta.language];
  const groups: LetterGroup[] = [];
  for (const entry of entries) {
    const heading = words.sources[entry.source ?? 'other'];
    let group = groups.at(-1);
    if (group?.heading !== heading) {
      group = { heading, items: [] };
      groups.push(group);
    }
    group.items.push({
      code: entry.code,
      title: entry.title,
      severity: entry.severity ? words.severities[entry.severity] : '',
      comment: entry.sections.comment || entry.title,
      response: entry.sections.response,
      unanswered: entry.read ? words.noResponse : words.notRead,
      changes: entry.sections.changes,
      location: entry.location,
    });
  }
  return { meta, words, groups };
}

/**
 * The paragraphs of a text, apart by a blank line; a paragraph keeps its
 * lines (a list's items), each with its spaces made one.
 */
export function paragraphsOf(text: string): string[] {
  return text
    .split(/\n\s*\n/)
    .map((one) =>
      one
        .split('\n')
        .map((line) => line.replace(/\s+/g, ' ').trim())
        .filter((line) => line !== '')
        .join('\n'),
    )
    .filter((one) => one !== '');
}

/** The heading of an item: its code and title, and its severity in brackets. */
export function itemHeading(item: LetterItem): string {
  const head = [item.code, item.title].filter((one) => one !== '').join(' — ');
  return item.severity ? `${head} [${item.severity}]` : head;
}

/**
 * Whether a file of the letter may hold `char` (a character of
 * `Array.from`): no control character but a tab and a line feed, no half of
 * a character (a surrogate alone, which no UTF-8 holds), no noncharacter
 * (U+FFFE, U+FFFF).
 */
export function writable(char: string): boolean {
  const code = char.codePointAt(0) ?? 0;
  if (code === 0x09 || code === 0x0a) return true;
  if (code < 0x20 || (code >= 0x7f && code <= 0x9f)) return false;
  return !(code >= 0xd800 && code <= 0xdfff) && code !== 0xfffe && code !== 0xffff;
}

/** The manuscript as the letter names it: its id and its title. */
export function manuscriptLine(meta: LetterMeta): string {
  return [meta.manuscriptId.trim(), meta.manuscriptTitle.trim()]
    .filter((one) => one !== '')
    .join(' — ');
}

/** A file name of the letter: its manuscript id where there is one. */
export function letterFileStem(meta: LetterMeta): string {
  const id = meta.manuscriptId.trim();
  return id ? `response-letter-${id}` : 'response-letter';
}
