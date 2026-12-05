/**
 * Tables as a Hangul document (`.hwpx`, OWPML in an OCF package): each
 * table its caption in bold, then a genuine three-line table (a 0.4 mm rule
 * over the header, 0.12 mm under it, 0.4 mm under the body, none at the
 * sides or between rows; the header repeated on every page), then its notes
 * in 9 pt, on A4.
 *
 * The rules are the cells' own borders, as Hangul draws a table's: the
 * first header row's tops, the last header row's bottoms, the last body
 * row's bottoms. The package is stored without compression with `mimetype`
 * first, as OCF requires (`zip-store.ts`).
 */
import { escapeXml, utf8, XML_DECLARATION } from '$lib/logic/xml.ts';
import { storedZip } from '$lib/logic/zip-store.ts';

import {
  columnWidths,
  widthOf,
  type AcademicTable,
  type Align,
  type TableCell,
} from '../table/model.ts';

import {
  borderFillId,
  CHAR,
  headerXml,
  INK,
  OWPML_NAMESPACES,
  PARA,
  type Rule,
} from './hwpx-header.ts';

/** The table's width: A4's text width (30 mm margins) less the table's outer margins. */
const TABLE_WIDTH = 41954;
const ROW_HEIGHT = 1500;

const PARA_OF: Record<Align, number> = { left: PARA.left, center: PARA.center, right: PARA.right };

/** Numbers the paragraphs of one section. */
class Ids {
  #next = 0;
  take(): number {
    const id = this.#next;
    this.#next += 1;
    return id;
  }
}

const run = (char: number, text: string): string =>
  `<hp:run charPrIDRef="${char}"><hp:t>${escapeXml(text)}</hp:t></hp:run>`;

const paragraph = (ids: Ids, para: number, content: string): string =>
  `<hp:p id="${ids.take()}" paraPrIDRef="${para}" styleIDRef="0" pageBreak="0" columnBreak="0" merged="0">${content}</hp:p>`;

interface Placed {
  row: number;
  column: number;
  width: number;
  header: boolean;
  top: Rule;
  bottom: Rule;
}

function tableCell(ids: Ids, value: TableCell | undefined, align: Align, at: Placed): string {
  const content = [
    value?.text ? run(CHAR.text, value.text) : run(CHAR.text, ''),
    value?.stars ? run(CHAR.raised, value.stars) : '',
  ].join('');
  return `<hp:tc name="" header="${at.header ? 1 : 0}" hasMargin="0" protect="0" editable="0" dirty="0" borderFillIDRef="${borderFillId(at.top, at.bottom)}"><hp:subList id="" textDirection="HORIZONTAL" lineWrap="BREAK" vertAlign="CENTER" linkListIDRef="0" linkListNextIDRef="0" textWidth="0" textHeight="0" hasTextRef="0" hasNumRef="0">${paragraph(ids, PARA_OF[align], content)}</hp:subList><hp:cellAddr colAddr="${at.column}" rowAddr="${at.row}"/><hp:cellSpan colSpan="1" rowSpan="1"/><hp:cellSz width="${at.width}" height="${ROW_HEIGHT}"/><hp:cellMargin left="510" right="510" top="141" bottom="141"/></hp:tc>`;
}

function tableXml(ids: Ids, table: AcademicTable, tableId: number): string {
  const columns = widthOf(table);
  const sizes = columnWidths(columns, TABLE_WIDTH);
  const rows = [...table.head, ...table.body];
  const lastHead = table.head.length - 1;
  const rowXml = rows.map((cells, row) => {
    const top: Rule = row === 0 ? 'thick' : 'none';
    const bottom: Rule = row === lastHead ? 'thin' : row === rows.length - 1 ? 'thick' : 'none';
    const tcs = sizes.map((width, column) =>
      tableCell(ids, cells[column], table.align[column] ?? 'left', {
        row,
        column,
        width,
        header: row <= lastHead,
        top,
        bottom,
      }),
    );
    return `<hp:tr>${tcs.join('')}</hp:tr>`;
  });
  const total = sizes.reduce((sum, width) => sum + width, 0);
  return `<hp:tbl id="${tableId}" zOrder="0" numberingType="TABLE" textWrap="TOP_AND_BOTTOM" textFlow="BOTH_SIDES" lock="0" dropcapstyle="None" pageBreak="CELL" repeatHeader="1" rowCnt="${rows.length}" colCnt="${columns}" cellSpacing="0" borderFillIDRef="${borderFillId('none', 'none')}" noAdjust="0"><hp:sz width="${total}" widthRelTo="ABSOLUTE" height="${ROW_HEIGHT * rows.length}" heightRelTo="ABSOLUTE" protect="0"/><hp:pos treatAsChar="0" affectLSpacing="0" flowWithText="1" allowOverlap="0" holdAnchorAndSO="0" vertRelTo="PARA" horzRelTo="PARA" vertAlign="TOP" horzAlign="LEFT" vertOffset="0" horzOffset="0"/><hp:outMargin left="283" right="283" top="283" bottom="283"/><hp:inMargin left="510" right="510" top="141" bottom="141"/>${rowXml.join('')}</hp:tbl>`;
}

const SECTION_PROPERTIES = `<hp:secPr id="" textDirection="HORIZONTAL" spaceColumns="1134" tabStop="8000" tabStopVal="4000" tabStopUnit="HWPUNIT" outlineShapeIDRef="0" memoShapeIDRef="0" textVerticalWidthHead="0" masterPageCnt="0"><hp:grid lineGrid="0" charGrid="0" wonggojiFormat="0"/><hp:startNum pageStartsOn="BOTH" page="0" pic="0" tbl="0" equation="0"/><hp:visibility hideFirstHeader="0" hideFirstFooter="0" hideFirstMasterPage="0" border="SHOW_ALL" fill="SHOW_ALL" hideFirstPageNum="0" hideFirstEmptyLine="0" showLineNumber="0"/><hp:lineNumberShape restartType="0" countBy="0" distance="0" startNumber="0"/><hp:pagePr landscape="WIDELY" width="59528" height="84186" gutterType="LEFT_ONLY"><hp:margin header="4252" footer="4252" gutter="0" left="8504" right="8504" top="5668" bottom="4252"/></hp:pagePr><hp:footNotePr><hp:autoNumFormat type="DIGIT" userChar="" prefixChar="" suffixChar=")" supscript="0"/><hp:noteLine length="-1" type="SOLID" width="0.12 mm" color="${INK}"/><hp:noteSpacing betweenNotes="283" belowLine="567" aboveLine="850"/><hp:numbering type="CONTINUOUS" newNum="1"/><hp:placement place="EACH_COLUMN" beneathText="0"/></hp:footNotePr><hp:endNotePr><hp:autoNumFormat type="DIGIT" userChar="" prefixChar="" suffixChar=")" supscript="0"/><hp:noteLine length="14692344" type="SOLID" width="0.12 mm" color="${INK}"/><hp:noteSpacing betweenNotes="0" belowLine="567" aboveLine="850"/><hp:numbering type="CONTINUOUS" newNum="1"/><hp:placement place="END_OF_DOCUMENT" beneathText="0"/></hp:endNotePr><hp:pageBorderFill type="BOTH" borderFillIDRef="1" textBorder="PAPER" headerInside="0" footerInside="0" fillArea="PAPER"><hp:offset left="1417" right="1417" top="1417" bottom="1417"/></hp:pageBorderFill></hp:secPr><hp:ctrl><hp:colPr id="" type="NEWSPAPER" layout="LEFT" colCount="1" sameSz="1" sameGap="0"/></hp:ctrl>`;

/** The section of `tables`: the first paragraph holds the section's properties and the first caption. */
export function sectionXml(tables: readonly AcademicTable[]): string {
  const ids = new Ids();
  const parts = tables.map((table, index) => {
    const caption = `${index === 0 ? `<hp:run charPrIDRef="${CHAR.text}">${SECTION_PROPERTIES}</hp:run>` : ''}${run(CHAR.bold, table.caption)}`;
    return [
      paragraph(ids, PARA.left, caption),
      paragraph(
        ids,
        PARA.left,
        `<hp:run charPrIDRef="${CHAR.text}">${tableXml(ids, table, index + 1)}</hp:run>`,
      ),
      ...table.notes.map((note) => paragraph(ids, PARA.justify, run(CHAR.small, note))),
      paragraph(ids, PARA.justify, run(CHAR.text, '')),
    ].join('');
  });
  return `${XML_DECLARATION}<hs:sec ${OWPML_NAMESPACES}>${parts.join('')}</hs:sec>`;
}

const VERSION = `${XML_DECLARATION}<hv:HCFVersion xmlns:hv="http://www.hancom.co.kr/hwpml/2011/version" tagetApplication="WORDPROCESSOR" major="5" minor="1" micro="0" buildNumber="1" os="1" xmlVersion="1.5" application="fvoci" appVersion="1"/>`;
const CONTAINER = `${XML_DECLARATION}<ocf:container xmlns:ocf="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:hpf="http://www.hancom.co.kr/schema/2011/hpf"><ocf:rootfiles><ocf:rootfile full-path="Contents/content.hpf" media-type="application/hwpml-package+xml"/></ocf:rootfiles></ocf:container>`;
const MANIFEST = `${XML_DECLARATION}<odf:manifest xmlns:odf="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"/>`;
const SETTINGS = `${XML_DECLARATION}<ha:HWPApplicationSetting xmlns:ha="http://www.hancom.co.kr/hwpml/2011/app" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0"><ha:CaretPosition listIDRef="0" paraIDRef="0" pos="0"/></ha:HWPApplicationSetting>`;

function contentHpf(title: string): string {
  return `${XML_DECLARATION}<opf:package ${OWPML_NAMESPACES} version="" unique-identifier="" id=""><opf:metadata><opf:title>${escapeXml(title)}</opf:title><opf:language>ko</opf:language><opf:meta name="creator" content="text">fvoci</opf:meta></opf:metadata><opf:manifest><opf:item id="header" href="Contents/header.xml" media-type="application/xml"/><opf:item id="section0" href="Contents/section0.xml" media-type="application/xml"/><opf:item id="settings" href="settings.xml" media-type="application/xml"/></opf:manifest><opf:spine><opf:itemref idref="header" linear="yes"/><opf:itemref idref="section0" linear="yes"/></opf:spine></opf:package>`;
}

/** The `.hwpx` of `tables`, one after another. */
export function tablesHwpx(tables: readonly AcademicTable[]): Uint8Array<ArrayBuffer> {
  return storedZip([
    { name: 'mimetype', bytes: utf8('application/hwp+zip') },
    { name: 'version.xml', bytes: utf8(VERSION) },
    { name: 'META-INF/container.xml', bytes: utf8(CONTAINER) },
    { name: 'META-INF/manifest.xml', bytes: utf8(MANIFEST) },
    { name: 'Contents/content.hpf', bytes: utf8(contentHpf(tables[0]?.caption ?? '')) },
    { name: 'Contents/header.xml', bytes: utf8(headerXml()) },
    { name: 'Contents/section0.xml', bytes: utf8(sectionXml(tables)) },
    { name: 'settings.xml', bytes: utf8(SETTINGS) },
  ]);
}

export const HWPX_TYPE = 'application/hwp+zip';
