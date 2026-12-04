/**
 * Which lines of a filing open a section, and what kind: a note to the
 * financial statements (`주석 14`, `14. 특수관계자 거래` among the notes,
 * `Note 11 — Contingencies`), an item of a 10-K or a 20-F (`Item 1A. Risk
 * Factors`), the key or critical audit matters of an auditor's report
 * (`핵심감사사항(KAM)`, `Critical Audit Matters`) and each matter in them,
 * or another heading of the report (`감사의견근거`, `PART II`, `# …`).
 *
 * Only a whole line is a heading, and only a short one that does not read
 * as a sentence: "see Note 12" and "(주석 14 참조)" in a paragraph open
 * nothing, nor does a line of a table of contents (`Item 1A. Risk Factors
 * …… 15`), nor `Note 12 describes …`.
 */

export type SectionKind = 'note' | 'item' | 'kam' | 'cam' | 'heading' | 'block';

/** A line that opens a section. */
export interface Heading {
  kind: SectionKind;
  /** The note's or item's number as written (`14`, `1A`); for a matter, its place among them. */
  number: string | undefined;
  /** Its words, without its number or marks: what sections are paired by. */
  label: string;
  /** It starts the notes: a numbered title after it is a note's. */
  opensNotes?: true;
}

/** Where the lines read so far have come to: among the notes, among key or critical audit matters. */
export interface Place {
  notes: boolean;
  audit: 'kam' | 'cam' | undefined;
}

/** The longest line that may be a heading. */
const MAX_HEADING = 120;
/** The longest title a numbered line may have to be a note's. */
const MAX_TITLE = 60;

/** The leaders of a table of contents: dots or ellipses run to the page. */
const LEADERS = /\.{4,}|…{2,}|·{4,}/;

/**
 * Whether a line, as written (its tabs not yet made spaces), is one of a table of contents:
 * leaders, or a page number set apart at its end by a tab or two spaces and more. A number
 * after one space is the title's own (`Note 3 — ASC 606`), or the heading's (`Note 11`). The
 * white space before the number is counted from the end, once: a pattern for it would try a
 * long run of tabs again from each of them.
 */
function contentsLine(line: string): boolean {
  if (LEADERS.test(line)) return true;
  const page = /\d{1,4}$/.exec(line);
  if (!page) return false;
  let at = page.index;
  let tab = false;
  while (at > 0 && /\s/.test(line[at - 1] ?? '')) {
    at -= 1;
    tab ||= line[at] === '\t';
  }
  return tab || page.index - at >= 2;
}
const KAM = /^(?:핵심\s*감사\s*사항|key\s+audit\s+matters?)(?:\s*\(\s*kams?\s*\))?$/i;
const CAM = /^critical\s+audit\s+matters?(?:\s*\(\s*cams?\s*\))?$/i;
const ITEM = /^item\s+(\d{1,2}[a-c]?)\s*[.:)—–-]?\s*(.*)$/i;
const NOTE_EN = /^note\s+(\d{1,3})\s*[.:)—–-]?\s*(.*)$/i;
const NOTE_KO = /^주석\s*(\d{1,3})\s*[.:)—–-]?\s*(.*)$/;
/** A numbered title, `14. 특수관계자 거래`: a period after the number, not a decimal point. */
const NUMBERED = /^(\d{1,3})\s*\.(?!\d)\s*(\S.*)$/;
const ROMAN = /^([IVX]{1,5})\s*[.)]\s+(\S.*)$/;
const PART = /^part\s+([ivx]{1,4})\b\s*[.:—–-]?\s*(.*)$/i;
const NOTES_START =
  /^(?:(?:연결\s*)?재무\s*제표에?\s*대한\s*)?주석$|^notes\s+to\s+(?:the\s+)?(?:consolidated\s+)?financial\s+statements$/i;
/** A matter among key or critical audit matters, by its mark: `(1)`, `1)`, `1.`, `①`, `가.`. */
const MATTER_MARK = /^(?:\((\d{1,2})\)|(\d{1,2})[.)](?!\d)|([①-⑳])|([가-하])\.)\s*(\S.*)$/;
/** A matter named so: `핵심감사사항 1: …`, `CAM 2 — …`. */
const MATTER_NAMED =
  /^(?:핵심\s*감사\s*사항|kam|cam|critical\s+audit\s+matter|key\s+audit\s+matter)\s*(\d{1,2})\s*[:.)—–-]\s*(\S.*)$/i;
/** A matter as an auditor's report titles it: `Revenue Recognition — Refer to Note 2 …`. */
const MATTER_REFER = /^(.{3,100}?)\s*[—–-]+\s*(?:refer\s+to|see)\s+notes?\s+\d+.*$/i;
/** The parts every matter has, which are no matter of their own. */
const MATTER_PART =
  /결정한\s*이유|다루어진\s*방법|감사\s*절차|^description\b|addressed|^how\s+(?:we|the)\b/i;
/** The words of the titles of notes, Korean: a numbered line with one is a note's even before `주석`. */
const NOTE_WORDS =
  /회사의\s*개요|일반\s*사항|회계\s*정책|회계\s*추정|계속\s*기업|우발|약정|특수\s*관계|현금|채권|재고\s*자산|유형\s*자산|무형\s*자산|투자\s*부동산|리스|차입금|사채|충당\s*부채|법인세|주당\s*(?:이익|손익)|영업\s*부문|부문\s*정보|금융\s*(?:상품|자산|부채)|위험\s*관리|자본금|잉여금|수익|매출|종업원\s*급여|퇴직\s*급여|보고\s*기간\s*후|매각\s*예정|공정\s*가치|관계\s*기업|종속\s*기업|담보|지급\s*보증|소송|정부\s*보조금|파생\s*상품/;

/** How a Korean sentence ends: `다.`, `요.`, or a verb's ending without the period (`있습니다`, `없다`). */
const KOREAN_SENTENCE_END = /[다요]\.$|(?:니다|있다|없다|한다|된다|이다|였다|었다|했다)$/;

/** The headings of an auditor's report, as `keyOf` writes them. */
const REPORT_HEADINGS = new Set([
  '독립된감사인의감사보고서',
  '감사의견',
  '감사의견근거',
  '계속기업관련중요한불확실성',
  '강조사항',
  '기타사항',
  '재무제표에대한경영진과지배기구의책임',
  '재무제표감사에대한감사인의책임',
  '내부회계관리제도감사의견',
  'reportofindependentregisteredpublicaccountingfirm',
  'opiniononthefinancialstatements',
  'basisforopinion',
  'goingconcern',
  'substantialdoubtaboutthecompanysabilitytocontinueasagoingconcern',
  'emphasisofmatter',
  'othermatter',
  'otherinformation',
]);

/** A text without anything but its letters and numbers, in lower case. */
export const keyOf = (text: string): string =>
  text
    .normalize('NFKC')
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]/gu, '');

/** A title without the number or mark it starts with, nor the colon or period it ends with. */
export function bareTitle(text: string): string {
  return text
    .replace(/^(?:\d{1,3}|[IVX]{1,5})\s*[.)]\s*|^\(\d{1,2}\)\s*/, '')
    .replace(/\s*\((?:계속|continued)\)$/i, '')
    .replace(/[\s.:：]+$/, '')
    .trim();
}

/** Whether the words after a number read as a sentence rather than a title. */
function readsAsSentence(words: string): boolean {
  if (KOREAN_SENTENCE_END.test(words) || /참조|참고/.test(words)) return true;
  if (/[.!?。]$/.test(words) && words.split(/\s+/).length > 6) return true;
  return /^[a-z]/.test(words);
}

/** The heading `words` after a number make, of `kind`; undefined when they read as a sentence. */
function numbered(kind: SectionKind, number: string, words: string): Heading | undefined {
  const label = bareTitle(words);
  if (label.length > MAX_TITLE * 2 || readsAsSentence(words)) return undefined;
  return { kind, number: number.toUpperCase(), label };
}

/** A matter among key or critical audit matters, when `text` titles one. */
function matterOf(text: string, kind: 'kam' | 'cam'): Heading | undefined {
  const named = MATTER_NAMED.exec(text);
  const marked = named ? undefined : MATTER_MARK.exec(text);
  const referred = named || marked ? undefined : MATTER_REFER.exec(text);
  const words = named?.[2] ?? marked?.[5] ?? referred?.[1];
  if (words === undefined || words.length > MAX_TITLE * 2) return undefined;
  const label = bareTitle(words.replace(MATTER_REFER, '$1'));
  if (MATTER_PART.test(label) || readsAsSentence(label)) return undefined;
  return { kind, number: named?.[1] ?? marked?.[1] ?? marked?.[2], label };
}

/**
 * An item, a note, or a part of a 10-K; undefined for a line of a table of contents (`contents`),
 * unless the line is the heading alone (`Note 11`, whose title is on the next line).
 */
function filingHeading(text: string, contents: boolean): Heading | undefined {
  const item = ITEM.exec(text);
  const note = item ? undefined : (NOTE_EN.exec(text) ?? NOTE_KO.exec(text));
  const part = item || note ? undefined : PART.exec(text);
  const words = (item ?? note ?? part)?.[2] ?? '';
  if (contents && words !== '') return undefined;
  if (item) return numbered('item', item[1] ?? '', item[2] ?? '');
  if (note) return numbered('note', note[1] ?? '', note[2] ?? '');
  if (part) return { kind: 'heading', number: undefined, label: bareTitle(text) };
  return undefined;
}

/** A numbered title: a note's among the notes or when its words are a note's, else none. */
function numberedTitle(text: string, place: Place): Heading | undefined {
  const found = NUMBERED.exec(text);
  if (!found) return undefined;
  const words = found[2] ?? '';
  if (REPORT_HEADINGS.has(keyOf(words)))
    return { kind: 'heading', number: undefined, label: words };
  if (words.length > MAX_TITLE || !(place.notes || NOTE_WORDS.test(words))) return undefined;
  return numbered('note', found[1] ?? '', words);
}

/** The heading a line is, where the lines before it have come to; undefined for any other line. */
export function headingOf(line: string, place: Place): Heading | undefined {
  const marked = /^\s*#{1,6}\s/.test(line);
  const text = line
    .replace(/\t+/g, ' ')
    .replace(/^\s*#{1,6}\s+/, '')
    .trim();
  if (text === '' || text.length > MAX_HEADING) return undefined;
  const bare = bareTitle(text);
  if (KAM.test(bare)) return { kind: 'kam', number: undefined, label: bare };
  if (CAM.test(bare)) return { kind: 'cam', number: undefined, label: bare };
  if (NOTES_START.test(bare))
    return { kind: 'heading', number: undefined, label: bare, opensNotes: true };
  const filing = filingHeading(text, contentsLine(line.trim()));
  if (filing) return filing;
  if (place.audit) {
    const matter = matterOf(text, place.audit);
    if (matter) return matter;
  }
  const note = numberedTitle(text, place);
  if (note) return note;
  const roman = ROMAN.exec(text);
  if (roman && (roman[2] ?? '').length <= MAX_TITLE && !readsAsSentence(roman[2] ?? '')) {
    return { kind: 'heading', number: undefined, label: bareTitle(roman[2] ?? '') };
  }
  if (REPORT_HEADINGS.has(keyOf(bare)) || marked) {
    return { kind: 'heading', number: undefined, label: bare };
  }
  return undefined;
}

/** Where the lines have come to after `heading`. */
export function placeAfter(place: Place, heading: Heading): Place {
  if (heading.kind === 'kam' || heading.kind === 'cam') return { ...place, audit: heading.kind };
  if (heading.opensNotes) return { notes: true, audit: undefined };
  if (heading.kind === 'item') return { notes: false, audit: undefined };
  return { ...place, audit: undefined };
}
