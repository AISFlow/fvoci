/**
 * A report (model.ts) as a Hangul document (`.hwpx`, OWPML in an OCF
 * package): its title, the lines under it, then each part under a heading:
 * the matrix of changes and the figures as tables with every rule drawn
 * (the header repeated on every page), the key changes as paragraphs ruled
 * at their left, sentences taken out struck through and those written anew
 * underlined. On A4. The package is stored without compression with
 * `mimetype` first, as OCF requires (`zip-store.ts`).
 */
import { escapeXml, utf8, XML_DECLARATION } from '$lib/logic/xml.ts';
import { storedZip } from '$lib/logic/zip-store.ts';

import { CHAR, FILL, headerXml, INK, OWPML_NAMESPACES, PARA } from './hwpx-head.ts';
import type { Callout, Report, ReportTable } from './model.ts';

/** The table's width: A4's text width (30 mm margins) less the table's outer margins. */
const TABLE_WIDTH = 41954;
const ROW_HEIGHT = 1200;

/** Numbers the paragraphs of the section. */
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

function widthsOf(columns: number): number[] {
  const weights = Array.from({ length: columns }, (_, at) => (at < 2 ? 3 : 2));
  const total = weights.reduce((sum, weight) => sum + weight, 0);
  return weights.map((weight) => Math.floor((TABLE_WIDTH * weight) / total));
}

function tableXml(ids: Ids, table: ReportTable, tableId: number): string {
  const widths = widthsOf(table.head.length);
  const rows = [table.head, ...table.rows];
  const rowXml = rows.map((cells, row) => {
    const tcs = widths.map(
      (width, column) =>
        `<hp:tc name="" header="${row === 0 ? 1 : 0}" hasMargin="0" protect="0" editable="0" dirty="0" borderFillIDRef="${FILL.cell}"><hp:subList id="" textDirection="HORIZONTAL" lineWrap="BREAK" vertAlign="CENTER" linkListIDRef="0" linkListNextIDRef="0" textWidth="0" textHeight="0" hasTextRef="0" hasNumRef="0">${paragraph(ids, PARA.left, run(row === 0 ? CHAR.bold : CHAR.text, cells[column] ?? ''))}</hp:subList><hp:cellAddr colAddr="${column}" rowAddr="${row}"/><hp:cellSpan colSpan="1" rowSpan="1"/><hp:cellSz width="${width}" height="${ROW_HEIGHT}"/><hp:cellMargin left="510" right="510" top="141" bottom="141"/></hp:tc>`,
    );
    return `<hp:tr>${tcs.join('')}</hp:tr>`;
  });
  const total = widths.reduce((sum, width) => sum + width, 0);
  return `<hp:tbl id="${tableId}" zOrder="0" numberingType="TABLE" textWrap="TOP_AND_BOTTOM" textFlow="BOTH_SIDES" lock="0" dropcapstyle="None" pageBreak="CELL" repeatHeader="1" rowCnt="${rows.length}" colCnt="${widths.length}" cellSpacing="0" borderFillIDRef="${FILL.none}" noAdjust="0"><hp:sz width="${total}" widthRelTo="ABSOLUTE" height="${ROW_HEIGHT * rows.length}" heightRelTo="ABSOLUTE" protect="0"/><hp:pos treatAsChar="0" affectLSpacing="0" flowWithText="1" allowOverlap="0" holdAnchorAndSO="0" vertRelTo="PARA" horzRelTo="PARA" vertAlign="TOP" horzAlign="LEFT" vertOffset="0" horzOffset="0"/><hp:outMargin left="283" right="283" top="283" bottom="283"/><hp:inMargin left="510" right="510" top="141" bottom="141"/>${rowXml.join('')}</hp:tbl>`;
}

const SECTION_PROPERTIES = `<hp:secPr id="" textDirection="HORIZONTAL" spaceColumns="1134" tabStop="8000" tabStopVal="4000" tabStopUnit="HWPUNIT" outlineShapeIDRef="0" memoShapeIDRef="0" textVerticalWidthHead="0" masterPageCnt="0"><hp:grid lineGrid="0" charGrid="0" wonggojiFormat="0"/><hp:startNum pageStartsOn="BOTH" page="0" pic="0" tbl="0" equation="0"/><hp:visibility hideFirstHeader="0" hideFirstFooter="0" hideFirstMasterPage="0" border="SHOW_ALL" fill="SHOW_ALL" hideFirstPageNum="0" hideFirstEmptyLine="0" showLineNumber="0"/><hp:lineNumberShape restartType="0" countBy="0" distance="0" startNumber="0"/><hp:pagePr landscape="WIDELY" width="59528" height="84186" gutterType="LEFT_ONLY"><hp:margin header="4252" footer="4252" gutter="0" left="8504" right="8504" top="5668" bottom="4252"/></hp:pagePr><hp:footNotePr><hp:autoNumFormat type="DIGIT" userChar="" prefixChar="" suffixChar=")" supscript="0"/><hp:noteLine length="-1" type="SOLID" width="0.12 mm" color="${INK}"/><hp:noteSpacing betweenNotes="283" belowLine="567" aboveLine="850"/><hp:numbering type="CONTINUOUS" newNum="1"/><hp:placement place="EACH_COLUMN" beneathText="0"/></hp:footNotePr><hp:endNotePr><hp:autoNumFormat type="DIGIT" userChar="" prefixChar="" suffixChar=")" supscript="0"/><hp:noteLine length="14692344" type="SOLID" width="0.12 mm" color="${INK}"/><hp:noteSpacing betweenNotes="0" belowLine="567" aboveLine="850"/><hp:numbering type="CONTINUOUS" newNum="1"/><hp:placement place="END_OF_DOCUMENT" beneathText="0"/></hp:endNotePr><hp:pageBorderFill type="BOTH" borderFillIDRef="${FILL.page}" textBorder="PAPER" headerInside="0" footerInside="0" fillArea="PAPER"><hp:offset left="1417" right="1417" top="1417" bottom="1417"/></hp:pageBorderFill></hp:secPr><hp:ctrl><hp:colPr id="" type="NEWSPAPER" layout="LEFT" colCount="1" sameSz="1" sameGap="0"/></hp:ctrl>`;

function calloutXml(ids: Ids, callout: Callout, marks: Report['marks']): string {
  const head =
    run(CHAR.bold, callout.title) +
    (callout.signals ? run(CHAR.text, ` · ${callout.signals}`) : '');
  return [
    paragraph(ids, PARA.ruled, head),
    ...(callout.renamed
      ? [
          paragraph(
            ids,
            PARA.ruled,
            run(CHAR.text, `${marks.renamed}: `) +
              run(CHAR.struck, callout.renamed.from) +
              run(CHAR.text, ' → ') +
              run(CHAR.underlined, callout.renamed.to),
          ),
        ]
      : []),
    ...callout.removed.map((sentence) =>
      paragraph(ids, PARA.ruled, run(CHAR.text, `${marks.removed}: `) + run(CHAR.struck, sentence)),
    ),
    ...callout.added.map((sentence) =>
      paragraph(
        ids,
        PARA.ruled,
        run(CHAR.text, `${marks.added}: `) + run(CHAR.underlined, sentence),
      ),
    ),
  ].join('');
}

/** The section of `report`: its first paragraph holds the section's properties and the title. */
export function sectionXml(report: Report): string {
  const ids = new Ids();
  let tables = 0;
  const table = (of: ReportTable): string => {
    tables += 1;
    return paragraph(
      ids,
      PARA.left,
      `<hp:run charPrIDRef="${CHAR.text}">${tableXml(ids, of, tables)}</hp:run>`,
    );
  };
  const heading = (text: string): string => paragraph(ids, PARA.left, run(CHAR.heading, text));
  const small = (text: string): string => paragraph(ids, PARA.justify, run(CHAR.small, text));
  const parts = [
    paragraph(
      ids,
      PARA.left,
      `<hp:run charPrIDRef="${CHAR.text}">${SECTION_PROPERTIES}</hp:run>${run(CHAR.title, report.title)}`,
    ),
    ...report.lines.map((line) => paragraph(ids, PARA.justify, run(CHAR.text, line))),
  ];
  if (report.matrix.rows.length > 0)
    parts.push(heading(report.headings.matrix), table(report.matrix));
  parts.push(...report.matrixNotes.map(small));
  if (report.callouts.length > 0) {
    parts.push(
      heading(report.headings.callouts),
      ...report.callouts.map((callout) => calloutXml(ids, callout, report.marks)),
    );
  }
  if (report.figures)
    parts.push(
      heading(report.headings.figures),
      table(report.figures),
      ...report.figureNotes.map(small),
    );
  return `${XML_DECLARATION}<hs:sec ${OWPML_NAMESPACES}>${parts.join('')}</hs:sec>`;
}

const VERSION = `${XML_DECLARATION}<hv:HCFVersion xmlns:hv="http://www.hancom.co.kr/hwpml/2011/version" tagetApplication="WORDPROCESSOR" major="5" minor="1" micro="0" buildNumber="1" os="1" xmlVersion="1.5" application="fvoci" appVersion="1"/>`;
const CONTAINER = `${XML_DECLARATION}<ocf:container xmlns:ocf="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:hpf="http://www.hancom.co.kr/schema/2011/hpf"><ocf:rootfiles><ocf:rootfile full-path="Contents/content.hpf" media-type="application/hwpml-package+xml"/></ocf:rootfiles></ocf:container>`;
const MANIFEST = `${XML_DECLARATION}<odf:manifest xmlns:odf="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"/>`;
const SETTINGS = `${XML_DECLARATION}<ha:HWPApplicationSetting xmlns:ha="http://www.hancom.co.kr/hwpml/2011/app" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0"><ha:CaretPosition listIDRef="0" paraIDRef="0" pos="0"/></ha:HWPApplicationSetting>`;

function contentHpf(title: string): string {
  return `${XML_DECLARATION}<opf:package ${OWPML_NAMESPACES} version="" unique-identifier="" id=""><opf:metadata><opf:title>${escapeXml(title)}</opf:title><opf:language>ko</opf:language><opf:meta name="creator" content="text">fvoci</opf:meta></opf:metadata><opf:manifest><opf:item id="header" href="Contents/header.xml" media-type="application/xml"/><opf:item id="section0" href="Contents/section0.xml" media-type="application/xml"/><opf:item id="settings" href="settings.xml" media-type="application/xml"/></opf:manifest><opf:spine><opf:itemref idref="header" linear="yes"/><opf:itemref idref="section0" linear="yes"/></opf:spine></opf:package>`;
}

/** The `.hwpx` of `report`. */
export function reportHwpx(report: Report): Uint8Array<ArrayBuffer> {
  return storedZip([
    { name: 'mimetype', bytes: utf8('application/hwp+zip') },
    { name: 'version.xml', bytes: utf8(VERSION) },
    { name: 'META-INF/container.xml', bytes: utf8(CONTAINER) },
    { name: 'META-INF/manifest.xml', bytes: utf8(MANIFEST) },
    { name: 'Contents/content.hpf', bytes: utf8(contentHpf(report.title)) },
    { name: 'Contents/header.xml', bytes: utf8(headerXml()) },
    { name: 'Contents/section0.xml', bytes: utf8(sectionXml(report)) },
    { name: 'settings.xml', bytes: utf8(SETTINGS) },
  ]);
}

export const HWPX_TYPE = 'application/hwp+zip';
