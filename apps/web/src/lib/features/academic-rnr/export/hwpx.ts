/**
 * The response letter as a Hangul document (`.hwpx`, OWPML in an OCF
 * package) in the form Korean journals ask for (심사답변서): a cover (the
 * title, the journal, the manuscript, the round, an opening note), then one
 * summary table of three columns, item and referee's comment, revision and
 * response, and where in the manuscript, its header row shaded and
 * repeated on every page, a row per item in the letter's order.
 *
 * A cell holds a paragraph for each line it has. A row is given the height
 * its longest cell needs (an estimate by the width of its characters: a
 * Hangul syllable a full em, a Latin letter half of one), for readers that
 * do not grow a row to its text. The package is stored without compression,
 * `mimetype` first, as OCF requires.
 */
import { escapeXml, utf8, XML_DECLARATION } from '$lib/logic/xml.ts';
import { storedZip } from '$lib/logic/zip-store.ts';

import { CHAR, FILL, headerXml, INK, OWPML_NAMESPACES, PARA } from './hwpx-header.ts';
import { manuscriptLine, paragraphsOf, type Letter, type LetterItem } from './letter.ts';

/** A4's text width with 30 mm margins, less the table's outer margins. */
const COLUMNS = [16_500, 18_454, 7_000] as const;
const CELL_MARGIN = { left: 510, right: 510, top: 141, bottom: 141 };
/** A line of 10 pt text at 150 %, in HWP units. */
const LINE = 1_500;
/** An em of 10 pt text, in HWP units. */
const EM = 1_000;

/** Numbers the paragraphs of the section. */
class Ids {
  #next = 0;
  take(): number {
    const id = this.#next;
    this.#next += 1;
    return id;
  }
}

/** A line of a cell or of the cover: its text, and how it looks. */
interface Line {
  text: string;
  char: number;
}

const run = (char: number, text: string): string =>
  `<hp:run charPrIDRef="${char}"><hp:t>${escapeXml(text)}</hp:t></hp:run>`;

const paragraph = (ids: Ids, para: number, content: string): string =>
  `<hp:p id="${ids.take()}" paraPrIDRef="${para}" styleIDRef="0" pageBreak="0" columnBreak="0" merged="0">${content}</hp:p>`;

/** The lines of a text: a line for each line of each paragraph. */
const linesOf = (text: string, char: number = CHAR.text): Line[] =>
  paragraphsOf(text).flatMap((one) => one.split('\n').map((line) => ({ text: line, char })));

/** What is an em wide: Hangul, CJK punctuation, Hanja and full-width forms. The rest is about half. */
const FULL_WIDTH =
  /[\u1100-\u11ff\u3000-\u303f\u3130-\u318f\u4e00-\u9fff\uac00-\ud7af\uf900-\ufaff\uff00-\uffef]/u;

/** How many lines `text` takes in a column `width` wide. */
function linesNeeded(text: string, width: number): number {
  let ems = 0;
  for (const char of text) ems += FULL_WIDTH.test(char) ? 1 : 0.55;
  return Math.max(1, Math.ceil((ems * EM) / (width - CELL_MARGIN.left - CELL_MARGIN.right)));
}

/** The height a cell of `lines` needs in a column `width` wide. */
const heightOf = (lines: readonly Line[], width: number): number =>
  lines.reduce((sum, line) => sum + linesNeeded(line.text, width) * LINE, 0) +
  CELL_MARGIN.top +
  CELL_MARGIN.bottom;

interface Placed {
  row: number;
  column: number;
  height: number;
  header: boolean;
  para: number;
}

function cell(ids: Ids, lines: readonly Line[], at: Placed): string {
  const shown = lines.length > 0 ? lines : [{ text: '', char: CHAR.text }];
  const content = shown.map((line) => paragraph(ids, at.para, run(line.char, line.text))).join('');
  const width = COLUMNS[at.column] ?? 0;
  return `<hp:tc name="" header="${at.header ? 1 : 0}" hasMargin="0" protect="0" editable="0" dirty="0" borderFillIDRef="${at.header ? FILL.head : FILL.cell}"><hp:subList id="" textDirection="HORIZONTAL" lineWrap="BREAK" vertAlign="${at.header ? 'CENTER' : 'TOP'}" linkListIDRef="0" linkListNextIDRef="0" textWidth="0" textHeight="0" hasTextRef="0" hasNumRef="0">${content}</hp:subList><hp:cellAddr colAddr="${at.column}" rowAddr="${at.row}"/><hp:cellSpan colSpan="1" rowSpan="1"/><hp:cellSz width="${width}" height="${at.height}"/><hp:cellMargin left="${CELL_MARGIN.left}" right="${CELL_MARGIN.right}" top="${CELL_MARGIN.top}" bottom="${CELL_MARGIN.bottom}"/></hp:tc>`;
}

/** The three cells of an item: what was asked, how it was answered, where. */
function itemCells(letter: Letter, heading: string, item: LetterItem): [Line[], Line[], Line[]] {
  const { words } = letter;
  const label = [item.code, heading, item.severity].filter((one) => one !== '').join(' · ');
  const asked: Line[] = [
    { text: label, char: CHAR.bold },
    ...(item.title && item.title !== item.comment ? [{ text: item.title, char: CHAR.bold }] : []),
    ...linesOf(item.comment),
  ];
  const response = linesOf(item.response);
  const answered: Line[] = [
    ...(response.length > 0 ? response : [{ text: item.unanswered, char: CHAR.italic }]),
    ...(item.changes.trim() !== ''
      ? [{ text: `${words.changes}:`, char: CHAR.bold }, ...linesOf(item.changes, CHAR.small)]
      : []),
  ];
  return [asked, answered, linesOf(item.location)];
}

function tableXml(ids: Ids, letter: Letter): string {
  const head = letter.words.columns.map((text) => [{ text, char: CHAR.bold }]);
  const rows: Line[][][] = [
    head,
    ...letter.groups.flatMap((group) =>
      group.items.map((item) => itemCells(letter, group.heading, item)),
    ),
  ];
  let total = 0;
  const rowXml = rows.map((cells, row) => {
    const height = Math.max(...cells.map((lines, column) => heightOf(lines, COLUMNS[column] ?? 1)));
    total += height;
    const tcs = cells.map((lines, column) =>
      cell(ids, lines, {
        row,
        column,
        height,
        header: row === 0,
        para: row === 0 || column === 2 ? PARA.center : PARA.left,
      }),
    );
    return `<hp:tr>${tcs.join('')}</hp:tr>`;
  });
  const width = COLUMNS.reduce((sum, one) => sum + one, 0);
  return `<hp:tbl id="1" zOrder="0" numberingType="TABLE" textWrap="TOP_AND_BOTTOM" textFlow="BOTH_SIDES" lock="0" dropcapstyle="None" pageBreak="CELL" repeatHeader="1" rowCnt="${rows.length}" colCnt="${COLUMNS.length}" cellSpacing="0" borderFillIDRef="${FILL.cell}" noAdjust="0"><hp:sz width="${width}" widthRelTo="ABSOLUTE" height="${total}" heightRelTo="ABSOLUTE" protect="0"/><hp:pos treatAsChar="0" affectLSpacing="0" flowWithText="1" allowOverlap="0" holdAnchorAndSO="0" vertRelTo="PARA" horzRelTo="PARA" vertAlign="TOP" horzAlign="LEFT" vertOffset="0" horzOffset="0"/><hp:outMargin left="283" right="283" top="283" bottom="283"/><hp:inMargin left="${CELL_MARGIN.left}" right="${CELL_MARGIN.right}" top="${CELL_MARGIN.top}" bottom="${CELL_MARGIN.bottom}"/>${rowXml.join('')}</hp:tbl>`;
}

const SECTION_PROPERTIES = `<hp:secPr id="" textDirection="HORIZONTAL" spaceColumns="1134" tabStop="8000" tabStopVal="4000" tabStopUnit="HWPUNIT" outlineShapeIDRef="0" memoShapeIDRef="0" textVerticalWidthHead="0" masterPageCnt="0"><hp:grid lineGrid="0" charGrid="0" wonggojiFormat="0"/><hp:startNum pageStartsOn="BOTH" page="0" pic="0" tbl="0" equation="0"/><hp:visibility hideFirstHeader="0" hideFirstFooter="0" hideFirstMasterPage="0" border="SHOW_ALL" fill="SHOW_ALL" hideFirstPageNum="0" hideFirstEmptyLine="0" showLineNumber="0"/><hp:lineNumberShape restartType="0" countBy="0" distance="0" startNumber="0"/><hp:pagePr landscape="WIDELY" width="59528" height="84186" gutterType="LEFT_ONLY"><hp:margin header="4252" footer="4252" gutter="0" left="8504" right="8504" top="5668" bottom="4252"/></hp:pagePr><hp:footNotePr><hp:autoNumFormat type="DIGIT" userChar="" prefixChar="" suffixChar=")" supscript="0"/><hp:noteLine length="-1" type="SOLID" width="0.12 mm" color="${INK}"/><hp:noteSpacing betweenNotes="283" belowLine="567" aboveLine="850"/><hp:numbering type="CONTINUOUS" newNum="1"/><hp:placement place="EACH_COLUMN" beneathText="0"/></hp:footNotePr><hp:endNotePr><hp:autoNumFormat type="DIGIT" userChar="" prefixChar="" suffixChar=")" supscript="0"/><hp:noteLine length="14692344" type="SOLID" width="0.12 mm" color="${INK}"/><hp:noteSpacing betweenNotes="0" belowLine="567" aboveLine="850"/><hp:numbering type="CONTINUOUS" newNum="1"/><hp:placement place="END_OF_DOCUMENT" beneathText="0"/></hp:endNotePr><hp:pageBorderFill type="BOTH" borderFillIDRef="${FILL.page}" textBorder="PAPER" headerInside="0" footerInside="0" fillArea="PAPER"><hp:offset left="1417" right="1417" top="1417" bottom="1417"/></hp:pageBorderFill></hp:secPr><hp:ctrl><hp:colPr id="" type="NEWSPAPER" layout="LEFT" colCount="1" sameSz="1" sameGap="0"/></hp:ctrl>`;

/** The section: the cover (its first paragraph holds the section's properties), then the table. */
export function sectionXml(letter: Letter): string {
  const ids = new Ids();
  const { meta, words } = letter;
  const detail = (name: string, value: string): string =>
    value
      ? paragraph(ids, PARA.left, `${run(CHAR.bold, `${name}: `)}${run(CHAR.text, value)}`)
      : '';
  const parts = [
    paragraph(
      ids,
      PARA.title,
      `<hp:run charPrIDRef="${CHAR.text}">${SECTION_PROPERTIES}</hp:run>${run(CHAR.title, words.title)}`,
    ),
    detail(words.journal, meta.journal.trim()),
    detail(words.manuscript, manuscriptLine(meta)),
    detail(words.round, words.rounds[meta.round]),
    paragraph(ids, PARA.justify, run(CHAR.text, '')),
    ...paragraphsOf(meta.opening).map((one) =>
      paragraph(ids, PARA.justify, run(CHAR.text, one.replace(/\n/g, ' '))),
    ),
    paragraph(
      ids,
      PARA.left,
      `<hp:run charPrIDRef="${CHAR.text}">${tableXml(ids, letter)}</hp:run>`,
    ),
    paragraph(ids, PARA.justify, run(CHAR.text, '')),
  ];
  return `${XML_DECLARATION}<hs:sec ${OWPML_NAMESPACES}>${parts.join('')}</hs:sec>`;
}

const VERSION = `${XML_DECLARATION}<hv:HCFVersion xmlns:hv="http://www.hancom.co.kr/hwpml/2011/version" tagetApplication="WORDPROCESSOR" major="5" minor="1" micro="0" buildNumber="1" os="1" xmlVersion="1.5" application="fvoci" appVersion="1"/>`;
const CONTAINER = `${XML_DECLARATION}<ocf:container xmlns:ocf="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:hpf="http://www.hancom.co.kr/schema/2011/hpf"><ocf:rootfiles><ocf:rootfile full-path="Contents/content.hpf" media-type="application/hwpml-package+xml"/></ocf:rootfiles></ocf:container>`;
const MANIFEST = `${XML_DECLARATION}<odf:manifest xmlns:odf="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"/>`;
const SETTINGS = `${XML_DECLARATION}<ha:HWPApplicationSetting xmlns:ha="http://www.hancom.co.kr/hwpml/2011/app" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0"><ha:CaretPosition listIDRef="0" paraIDRef="0" pos="0"/></ha:HWPApplicationSetting>`;

/** The package's description: its title, and the letter's language (`ko`, `en`). */
function contentHpf(title: string, language: string): string {
  return `${XML_DECLARATION}<opf:package ${OWPML_NAMESPACES} version="" unique-identifier="" id=""><opf:metadata><opf:title>${escapeXml(title)}</opf:title><opf:language>${escapeXml(language)}</opf:language><opf:meta name="creator" content="text">fvoci</opf:meta></opf:metadata><opf:manifest><opf:item id="header" href="Contents/header.xml" media-type="application/xml"/><opf:item id="section0" href="Contents/section0.xml" media-type="application/xml"/><opf:item id="settings" href="settings.xml" media-type="application/xml"/></opf:manifest><opf:spine><opf:itemref idref="header" linear="yes"/><opf:itemref idref="section0" linear="yes"/></opf:spine></opf:package>`;
}

/** The `.hwpx` of the letter. */
export function letterHwpx(letter: Letter): Uint8Array<ArrayBuffer> {
  const title = manuscriptLine(letter.meta) || letter.words.title;
  return storedZip([
    { name: 'mimetype', bytes: utf8('application/hwp+zip') },
    { name: 'version.xml', bytes: utf8(VERSION) },
    { name: 'META-INF/container.xml', bytes: utf8(CONTAINER) },
    { name: 'META-INF/manifest.xml', bytes: utf8(MANIFEST) },
    { name: 'Contents/content.hpf', bytes: utf8(contentHpf(title, letter.meta.language)) },
    { name: 'Contents/header.xml', bytes: utf8(headerXml()) },
    { name: 'Contents/section0.xml', bytes: utf8(sectionXml(letter)) },
    { name: 'settings.xml', bytes: utf8(SETTINGS) },
  ]);
}

export const HWPX_TYPE = 'application/hwp+zip';
