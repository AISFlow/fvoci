/**
 * The lines of a decision letter, each read as what it is: a referee's
 * heading ("Reviewer 2:", "심사위원 B", "Comments from the Associate
 * Editor"), a section's ("Major comments", "기타 의견"), the start of a
 * numbered or bulleted comment ("1.", "(2)", "Comment 3:", "①", "-"), a
 * label to pass over ("Comments to the Author"), text, or a blank. Only
 * the line itself is read: what it is among the others is
 * decision-letter.ts's business.
 */
import {
  REVIEWER_MARK,
  reviewerOfMark,
  type RnrSeverity,
  type RnrSource,
} from '$lib/logic/rnr-schema.ts';

export type Line =
  | { kind: 'blank' }
  | { kind: 'label' }
  | { kind: 'source'; source: RnrSource; rest: string }
  | { kind: 'section'; severity: RnrSeverity; rest: string }
  | { kind: 'numbered'; rest: string }
  | { kind: 'bullet'; rest: string }
  | { kind: 'text'; text: string };

/** What a heading is written in: Markdown's marks, emphasis, brackets, symbols before it. */
function undecorated(line: string): string {
  return line
    .replace(/^#{1,6}\s+/, '')
    .replace(/^[■□▶▷◆◇●○◎※►▪]\s*/u, '')
    .replace(/^(\*\*|__|\*|_)(.+)\1(?=\s*[:：]?\s*$|\s*[:：])/u, '$2')
    .replace(/^[[<【〈《(]([^\]>】〉》)]+)[\]>】〉》)]\s*(?=[:：]|$)/u, (_, inside: string) =>
      inside.trim(),
    )
    .trim();
}

/** The longest line read as a heading: one longer is text, and no pattern of a heading is tried on it. */
const HEADING_LINE = 200;

/** A line's head and what follows its colon, where the colon comes early. */
function splitColon(line: string): [string, string] {
  const at = line.search(/[:：]/u);
  if (at < 0 || at > 60) return [line, ''];
  return [line.slice(0, at), line.slice(at + 1).trim()];
}

/** The words around a referee's name that say nothing of which one it is. */
function bare(head: string): string {
  return head
    .toLowerCase()
    .replace(/\s*\([^)]*\)\s*/g, ' ')
    .replace(/^(?:comments?|remarks?|report|reviews?)\s+(?:from|of|by)\s+(?:the\s+)?/, '')
    .replace(/^response\s+to\s+(?:the\s+)?/, '')
    .replace(
      /(?:'s|’s|s')?\s*(?:comments?|remarks?|reports?|reviews?)(?:\s+(?:to|for)\s+(?:the\s+)?authors?)?$/,
      '',
    )
    .replace(/\s*(?:의\s*)?(?:심사\s*)?(?:의견|코멘트|소견|평가)(?:서)?$/u, '')
    .replace(/\s+/g, ' ')
    .trim();
}

const reviewer = (mark: string | undefined): RnrSource | undefined =>
  mark === undefined ? undefined : reviewerOfMark(mark);

/** "Reviewer 2", "Referee #B", "Reviewer No. II"; "심사위원 2", "심사자 나"; a mark alone after a colon. */
const ENGLISH = new RegExp(
  String.raw`^(?:reviewer|referee)\s*(?:(?:#|no\.)\s*)?(${REVIEWER_MARK})$`,
);
const KOREAN = new RegExp(String.raw`^(?:심사\s*위원|심사자)\s*(?:#\s*)?(${REVIEWER_MARK})$`, 'u');
const LONE_MARK = new RegExp(String.raw`^(?:#\s*)?(${REVIEWER_MARK})$`, 'i');

/** The referee a bare head names. */
function headNamed(head: string): RnrSource | undefined {
  if (/^(?:associate|handling|academic)\s+editor$|^ae$|^담당\s*편집\s*위원$/u.test(head)) {
    return 'associate';
  }
  if (
    /^(?:the\s+)?editor(?:[- ]in[- ]chief)?$|^편집\s*위원장$|^편집장$|^편집\s*위원회?$/u.test(head)
  ) {
    return 'editor';
  }
  const english = ENGLISH.exec(head);
  if (english) return reviewer(english[1]);
  const korean = KOREAN.exec(head);
  if (korean) return reviewer(korean[1]);
  const nth = /^제\s*(\d)\s*심사\s*(?:위원|자)$/u.exec(head);
  return nth ? reviewer(nth[1]) : undefined;
}

/**
 * The referee a heading names, and what of its line is left after the
 * colon: nothing where the mark there is the referee's ("Reviewer: II", as
 * ScholarOne writes it), else all of it.
 */
function sourceNamed(head: string, rest: string): [RnrSource, string] | undefined {
  const named = headNamed(head);
  if (named) return [named, rest];
  const lone = /^(?:reviewer|referee)$/.test(head) ? LONE_MARK.exec(rest) : null;
  const marked = lone ? reviewer(lone[1]?.toLowerCase()) : undefined;
  return marked ? [marked, ''] : undefined;
}

const MAJOR =
  /^(?:(?:major|main|principal|key|substantive|essential)\s+(?:comments?|issues?|concerns?|points?|revisions?|remarks?)|major|주요\s*(?:의견|수정\s*사항|지적\s*사항|사항)?|중요\s*(?:의견|사항)|핵심\s*의견|대\s*수정)$/u;
const MINOR =
  /^(?:(?:minor|other|additional|specific|small|further)\s+(?:comments?|issues?|concerns?|points?|revisions?|remarks?)|minor|minor\s+(?:and|&)\s+editorial\s+comments?|(?:기타|사소한|경미한|세부|부수적인?|추가)\s*(?:의견|수정\s*사항|사항|지적\s*사항)?|소\s*수정)$/u;
const EDITORIAL =
  /^(?:(?:editorial|typographical|typos?|language|presentation|formatting|writing)(?:\s+(?:comments?|issues?|points?|corrections?|errors?|remarks?))?|(?:편집|표기|오탈자|맞춤법|문법)(?:\s*상)?\s*(?:의견|사항|수정|오류)?)$/u;

function sectionNamed(head: string): RnrSeverity | undefined {
  const text = head
    .toLowerCase()
    .replace(/^(?:[ivx]{1,4}|\d{1,2}|[a-c])[.)]\s+/, '')
    .replace(/\s+/g, ' ')
    .trim();
  if (MAJOR.test(text)) return 'major';
  if (EDITORIAL.test(text)) return 'editorial';
  if (MINOR.test(text)) return 'minor';
  return undefined;
}

const LABEL =
  /^(?:(?:comments?|remarks?)\s+(?:to|for)\s+(?:the\s+)?(?:authors?|editors?)|(?:recommendation|decision|manuscript\s+(?:id|number|no\.?|title)|date|subject|re|to|from|cc)\s*[:：].*|(?:심사\s*)?(?:판정|결과)\s*[:：].*|-{3,}|={3,}|_{3,}|\*{3,})$/iu;

const NUMBERED =
  /^(?:\(?\d{1,3}[.)\]](?=\s|$)|\[\d{1,3}\]|\d{1,3}(?:\.\d{1,3})+(?=\s)|#\s?\d{1,3}[.:)]?(?=\s)|(?:comment|point|issue|concern|question|remark|query)\s*(?:#\s*)?\d{1,3}\s*[:.)\-–—]|(?:q|c)\s?\d{1,3}\s*[:.)]|(?:r\d|e|ae)\.\d{1,3}\s*[:.)]?(?=\s)|(?:의견|코멘트|지적\s*사항|질문|요청)\s*\d{1,3}\s*[:.)\-–—]?|[①-⑳]|[가-하][.)](?=\s))\s*/iu;
const BULLET = /^[-*•·▪◦○●■□–]\s+/u;

/** A line's emphasis taken off its marker: `**1.** text` reads as `1. text`. */
const unemphasized = (line: string): string =>
  line.replace(/^(\*\*|__)([^*_]{1,40}?)\1/u, '$2').replace(/^#{1,6}\s+(?=\S)/, '');

/** What `raw`, one line of a letter, is. */
export function readLine(raw: string): Line {
  const line = raw.trim();
  if (line === '') return { kind: 'blank' };
  const plain = line.length <= HEADING_LINE ? undecorated(line) : '';
  if (plain !== '' && plain.length <= 160) {
    const [head, rest] = splitColon(plain);
    const named = sourceNamed(bare(head), rest);
    if (named) return { kind: 'source', source: named[0], rest: named[1] };
    const severity = sectionNamed(head);
    if (severity) return { kind: 'section', severity, rest };
    if (LABEL.test(plain)) return { kind: 'label' };
  }
  const marked = unemphasized(line);
  const numbered = NUMBERED.exec(marked);
  if (numbered) return { kind: 'numbered', rest: marked.slice(numbered[0].length).trim() };
  const bullet = BULLET.exec(marked);
  if (bullet) return { kind: 'bullet', rest: marked.slice(bullet[0].length).trim() };
  return { kind: 'text', text: line };
}

/**
 * The text as the parser reads it: one form of each character (NFC), lines
 * ended by a line feed, no control character but the line feed (a tab is a
 * space), no space of zero width, and a non-breaking space a space.
 */
export function cleanLetter(text: string): string {
  const spaced = text
    .normalize('NFC')
    .replace(/\r\n?/g, '\n')
    .replace(/[\t\u00a0\u3000]/g, ' ')
    .replace(/[\u200b-\u200d\u2060\ufeff]/g, '');
  return withoutControls(spaced);
}

/** `text` without control characters (but its line breaks) and halves of a surrogate pair alone. */
function withoutControls(text: string): string {
  let kept = '';
  for (const char of text) {
    const code = char.codePointAt(0) ?? 0;
    const control = (code < 0x20 && code !== 0x0a) || (code >= 0x7f && code <= 0x9f);
    if (!control && !(code >= 0xd800 && code <= 0xdfff)) kept += char;
  }
  return kept;
}
