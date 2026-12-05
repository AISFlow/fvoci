/**
 * The paragraphs of a Word or Hangul package as the studio edits them: the
 * paragraphs of the body and of its tables' cells, each with its text, its
 * level where it is a heading, and its cell where it is in a table.
 *
 * A paragraph's text is the text of its own runs (`w:t`, `hp:t`), kept as
 * the runs of text it was written in (`segments`), so that an edit changes
 * only the runs it touches and every run keeps its formatting.
 *
 * What the studio cannot edit as text is left as it is: a paragraph holding a
 * tab, a line break, a field, a tracked change or an object is shown and not
 * edited (`locked`), and paragraphs in headers, footers, notes, text boxes
 * and shapes are not shown at all; they stay in the file as they were.
 */
import { CellPlaces, type Cell } from './studio-cells.ts';
import {
  attributeOf,
  decodeText,
  elementsOf,
  elementsUnder,
  type XmlElement,
} from './studio-xml.ts';

export type PackageFormat = 'docx' | 'hwpx';

/** A run of a paragraph's text: the text between the tags of one `w:t` or `hp:t`. */
export interface Segment {
  /** Where its markup starts and ends in the part. */
  readonly start: number;
  readonly end: number;
  readonly text: string;
  /** Where its start tag ends, before `>`; and whether it says to keep its spaces. */
  readonly tagEnd: number;
  readonly preserved: boolean;
  /** Where an `xml:space` it has that says otherwise is written in its start tag (with its space before). */
  readonly space?: { readonly start: number; readonly end: number } | undefined;
}

/** An `xml:space` attribute in a start tag, with the white space before it. */
const SPACE_ATTRIBUTE = /\sxml:space\s*=\s*(?:"[^"]*"|'[^']*')/;

/** Where text is put into a paragraph that has no run of text yet. */
export interface Insertion {
  readonly at: number;
  /** The markup before and after the text, the text escaped between them. */
  readonly before: string;
  readonly after: string;
  /** Markup this replaces from `at` (an empty run written `<hp:run …/>`). */
  readonly replaces: number;
}

export interface Block {
  readonly part: string;
  readonly text: string;
  readonly level: number;
  readonly cell: Cell | undefined;
  readonly locked: boolean;
  readonly segments: readonly Segment[];
  readonly insertion: Insertion | undefined;
  /** The layout a Hangul paragraph keeps of its lines, dropped when its text changes. */
  readonly layout: { readonly start: number; readonly end: number } | undefined;
}

const W =
  /^(?:http:\/\/schemas\.openxmlformats\.org\/wordprocessingml\/2006\/main|http:\/\/purl\.oclc\.org\/ooxml\/wordprocessingml\/main)$/;
const HP = /^http:\/\/www\.hancom\.co\.kr\/hwpml\/\d{4}\/paragraph$/;

/** Elements a Word paragraph shown may be inside of. */
const WORD_PATH = new Set([
  'document',
  'body',
  'tbl',
  'tr',
  'tc',
  'sdt',
  'sdtContent',
  'customXml',
]);
/** What in a Word paragraph's runs is no plain text: such a paragraph is not edited. */
const WORD_LOCKS = new Set([
  'tab',
  'br',
  'cr',
  'sym',
  'ptab',
  'fldChar',
  'instrText',
  'fldSimple',
  'ins',
  'del',
  'moveFrom',
  'moveTo',
  'drawing',
  'pict',
  'object',
  'footnoteReference',
  'endnoteReference',
  'noBreakHyphen',
  'softHyphen',
  'delText',
  'ruby',
]);
/** Elements a Hangul paragraph shown may be inside of. */
const HANGUL_PATH = new Set(['sec', 'p', 'run', 'tbl', 'tr', 'tc', 'subList']);
/** What a Hangul run may hold besides text, in a paragraph that is edited. */
const HANGUL_RUN_PLAIN = new Set(['t', 'secPr', 'ctrl']);
/** What a control may hold in a paragraph that is edited. */
const HANGUL_CTRL_PLAIN = new Set([
  'colPr',
  'pageHiding',
  'pageNumCtrl',
  'pageNum',
  'newNum',
  'header',
  'footer',
]);

const isWord = (element: XmlElement, local: string): boolean =>
  element.local === local && W.test(element.ns);
/** What a tracked change of a paragraph's mark is written as, in its properties' run properties. */
const WORD_TRACKED = new Set(['ins', 'del', 'moveFrom', 'moveTo']);
/** How a Word content control says its content is not to be edited. */
const CONTENT_LOCKS = new Set(['contentLocked', 'sdtContentLocked']);

/** Whether a Word content control (`w:sdt`) is locked against edits of its content. */
function contentLocked(control: XmlElement): boolean {
  const properties = elementsOf(control).find((each) => isWord(each, 'sdtPr'));
  const lock = properties && elementsOf(properties).find((each) => isWord(each, 'lock'));
  return CONTENT_LOCKS.has((lock && attributeOf(lock, 'val')) ?? '');
}

/** Whether a Word paragraph is inside a content control locked against edits. */
const lockedRound = (element: XmlElement): boolean =>
  isWord(element, 'sdt') && contentLocked(element);

/**
 * Whether a Word paragraph is not to be edited for its mark: inserted or
 * deleted with changes tracked (`w:pPr/w:rPr/w:del`).
 */
function markLocked(paragraph: XmlElement): boolean {
  const properties = elementsOf(paragraph).find((each) => isWord(each, 'pPr'));
  const mark = properties && elementsOf(properties).find((each) => isWord(each, 'rPr'));
  return !!mark && elementsOf(mark).some((each) => WORD_TRACKED.has(each.local));
}
const isHangul = (element: XmlElement, local: string): boolean =>
  element.local === local && HP.test(element.ns);

/**
 * Whether anything above a paragraph is `such`: an element out of the part's
 * flow (in neither the body nor a table's cell), a locked content control.
 * Each element above a part's paragraphs is asked about once, for all the
 * paragraphs under it: tables nested thousands deep are read in a time that
 * grows as they do.
 */
function anyAbove(such: (element: XmlElement) => boolean): (paragraph: XmlElement) => boolean {
  /** Whether an element, or one above it, is such. */
  const known = new Map<XmlElement, boolean>();
  return (paragraph) => {
    const walked: XmlElement[] = [];
    let found = false;
    for (let above = paragraph.parent; above; above = above.parent) {
      const told = known.get(above);
      if (told !== undefined) {
        found = told;
        break;
      }
      walked.push(above);
      if (such(above)) {
        found = true;
        break;
      }
    }
    for (const each of walked) known.set(each, found);
    return found;
  };
}

/** Whether a part's paragraphs are in its flow: nothing above them but what `path` names. */
function flowOf(path: ReadonlySet<string>): (paragraph: XmlElement) => boolean {
  const outside = anyAbove((element) => !path.has(element.local));
  return (paragraph) => !outside(paragraph);
}

/**
 * The descendants of a Word paragraph that are its own content: not inside another paragraph,
 * and not its properties (whose tab stops are `w:tab` too).
 */
function* own(element: XmlElement): Generator<XmlElement> {
  const properties = (child: XmlElement): boolean => child.local === 'pPr' || child.local === 'rPr';
  for (const child of elementsUnder(element, (child) => child.local !== 'p' && !properties(child)))
    if (!properties(child)) yield child;
}

/** The text a run of text holds between whatever else it holds, to be shown. */
function shownText(xml: string, element: XmlElement): string {
  return element.children
    .map((child) =>
      child.type !== 'text'
        ? ''
        : child.cdata
          ? // `<![CDATA[` … `]]>`: the text between, as it is (no entity in it is one).
            xml.slice(child.start + 9, child.end - 3)
          : decodeText(xml.slice(child.start, child.end)),
    )
    .join('');
}

/** A run of text as a segment; undefined for one that holds anything but text. */
function segmentOf(xml: string, element: XmlElement): Segment | undefined | 'empty' {
  if (element.selfClosing) return 'empty';
  const raw = xml.slice(element.openEnd, element.closeStart);
  // Markup that is not text (an element, CDATA, a comment or processing instruction, which the
  // reader skips) would be written over with the text: such a run is not edited.
  if (
    element.children.some((child) => child.type === 'element' || child.cdata) ||
    raw.includes('<!--') ||
    raw.includes('<?')
  ) {
    return undefined;
  }
  const preserved = element.attributes.get('xml:space') === 'preserve';
  const space = preserved
    ? undefined
    : SPACE_ATTRIBUTE.exec(xml.slice(element.start, element.openEnd - 1));
  return {
    start: element.openEnd,
    end: element.closeStart,
    text: decodeText(raw),
    tagEnd: element.openEnd - 1,
    preserved,
    space: space
      ? { start: element.start + space.index, end: element.start + space.index + space[0].length }
      : undefined,
  };
}

interface Found {
  segments: Segment[];
  locked: boolean;
  /** The text shown: the segments', and that of runs of text that are not segments. */
  shown: string;
}

/** A Word paragraph's runs of text; `round`: whether what is round it locks it. */
function wordRuns(xml: string, paragraph: XmlElement, round: boolean): Found {
  const segments: Segment[] = [];
  let locked = round || markLocked(paragraph);
  let shown = '';
  for (const element of own(paragraph)) {
    if (
      element.local === 'AlternateContent' ||
      (W.test(element.ns) && WORD_LOCKS.has(element.local)) ||
      (isWord(element, 'sdt') && contentLocked(element))
    ) {
      locked = true;
    } else if (isWord(element, 't')) {
      const segment = segmentOf(xml, element);
      if (segment === undefined || segment === 'empty') locked = true;
      else segments.push(segment);
      shown += shownText(xml, element);
    }
  }
  return { segments, locked, shown };
}

/** Where a Word paragraph without text takes a run of it: before its end tag. */
function wordInsertion(paragraph: XmlElement): Insertion {
  const w = paragraph.prefix ? `${paragraph.prefix}:` : '';
  if (paragraph.selfClosing) {
    // `<w:p/>` becomes `<w:p><w:r><w:t …>…</w:t></w:r></w:p>`.
    return {
      at: paragraph.openEnd - 2,
      before: `><${w}r><${w}t xml:space="preserve">`,
      after: `</${w}t></${w}r></${w}p>`,
      replaces: 2,
    };
  }
  return {
    at: paragraph.closeStart,
    before: `<${w}r><${w}t xml:space="preserve">`,
    after: `</${w}t></${w}r>`,
    replaces: 0,
  };
}

/** The Word paragraphs of `body`'s part, given the levels its styles say. */
export function wordBlocks(
  part: string,
  xml: string,
  root: XmlElement,
  levelOf: (paragraph: XmlElement) => number,
): Block[] {
  const blocks: Block[] = [];
  const cells = new CellPlaces();
  const inFlow = flowOf(WORD_PATH);
  const inLocked = anyAbove(lockedRound);
  // What a paragraph holds is its own (its runs): the walk goes no further into one.
  for (const child of elementsUnder(root, (element) => !isWord(element, 'p'))) {
    if (!isWord(child, 'p') || !inFlow(child)) continue;
    const { segments, locked, shown } = wordRuns(xml, child, inLocked(child));
    blocks.push({
      part,
      text: shown,
      level: levelOf(child),
      cell: cells.of(child),
      locked,
      segments,
      insertion: segments.length === 0 && !locked ? wordInsertion(child) : undefined,
      layout: undefined,
    });
  }
  return blocks;
}

function hangulRuns(
  xml: string,
  paragraph: XmlElement,
): Found & { objects: boolean; runs: XmlElement[] } {
  const segments: Segment[] = [];
  const runs: XmlElement[] = [];
  let locked = false;
  let objects = false;
  let shown = '';
  for (const run of elementsOf(paragraph).filter((each) => isHangul(each, 'run'))) {
    runs.push(run);
    for (const item of elementsOf(run)) {
      if (!HANGUL_RUN_PLAIN.has(item.local)) objects = true;
      else if (item.local === 'ctrl') {
        if (elementsOf(item).some((each) => !HANGUL_CTRL_PLAIN.has(each.local))) locked = true;
      } else if (item.local === 't') {
        const segment = segmentOf(xml, item);
        if (segment === undefined) locked = true;
        else if (segment !== 'empty') segments.push(segment);
        shown += shownText(xml, item);
      }
    }
  }
  return { segments, locked, objects, runs, shown };
}

/** Where a Hangul paragraph without text takes some: in its last run, or a run of its own. */
function hangulInsertion(paragraph: XmlElement, runs: readonly XmlElement[]): Insertion {
  const hp = paragraph.prefix ? `${paragraph.prefix}:` : '';
  if (paragraph.selfClosing) {
    return {
      at: paragraph.openEnd - 2,
      before: `><${hp}run charPrIDRef="0"><${hp}t>`,
      after: `</${hp}t></${hp}run></${hp}p>`,
      replaces: 2,
    };
  }
  const run = runs.at(-1);
  // Into a run that is there, its text goes under the run's own prefix (`h:` may stand for the
  // paragraph's namespace as well as `hp:`): its end tag has to match its start tag.
  const r = run?.prefix ? `${run.prefix}:` : '';
  if (run?.selfClosing) {
    // `<hp:run charPrIDRef="0"/>` becomes `<hp:run charPrIDRef="0"><hp:t>…</hp:t></hp:run>`.
    return { at: run.openEnd - 2, before: `><${r}t>`, after: `</${r}t></${r}run>`, replaces: 2 };
  }
  if (run) return { at: run.closeStart, before: `<${r}t>`, after: `</${r}t>`, replaces: 0 };
  const layout = elementsOf(paragraph).find((each) => each.local === 'linesegarray');
  return {
    at: layout?.start ?? paragraph.closeStart,
    before: `<${hp}run charPrIDRef="0"><${hp}t>`,
    after: `</${hp}t></${hp}run>`,
    replaces: 0,
  };
}

/** The Hangul paragraphs of a section's part, given the levels its styles say. */
export function hangulBlocks(
  part: string,
  xml: string,
  root: XmlElement,
  levelOf: (paragraph: XmlElement) => number,
): Block[] {
  const blocks: Block[] = [];
  const cells = new CellPlaces();
  const inFlow = flowOf(HANGUL_PATH);
  // What a paragraph holds (a table, its cells' paragraphs) comes after it.
  for (const child of elementsUnder(root)) {
    if (!isHangul(child, 'p') || !inFlow(child)) continue;
    const { segments, locked, objects, runs, shown } = hangulRuns(xml, child);
    // A paragraph that holds a table (or a picture) and no text of its own is where that is.
    if (objects && shown === '') continue;
    const layout = elementsOf(child).find((each) => each.local === 'linesegarray');
    blocks.push({
      part,
      text: shown,
      level: levelOf(child),
      cell: cells.of(child),
      locked: locked || objects,
      segments,
      insertion: segments.length === 0 && !locked ? hangulInsertion(child, runs) : undefined,
      layout: layout ? { start: layout.start, end: layout.end } : undefined,
    });
  }
  return blocks;
}

/** A heading level, 1 to 6, from an outline level counted from 0; 0 for none. */
export function outlineLevel(value: string | undefined): number {
  const level = value === undefined ? NaN : Number(value);
  return Number.isInteger(level) && level >= 0 && level < 6 ? level + 1 : 0;
}

/** A heading level from a style's name ("heading 2", "개요 3", "Outline 1"); 0 for none. */
export function levelOfStyleName(name: string | undefined): number {
  if (!name) return 0;
  if (/^title$/i.test(name.trim())) return 1;
  const match = /^(?:heading|outline|개요|제목)\s*(\d)$/i.exec(name.trim());
  const level = match ? Number(match[1]) : 0;
  return level >= 1 && level <= 6 ? level : 0;
}

export { attributeOf };
