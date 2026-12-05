/**
 * Tables as a Word document (`.docx`, WordprocessingML in an OPC package):
 * each table its caption in bold, then a genuine three-line table (the
 * table's own top and bottom borders 1.5 pt, a 0.75 pt rule under the last
 * header row, no vertical and no inside borders, the header repeated on
 * every page), then its notes in 9 pt. Times New Roman for Latin text and
 * Batang for Hangul; A4 with one-inch margins.
 *
 * The package is stored without compression (`zip-store.ts`), which every
 * OPC reader opens.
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

const W = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const PACKAGE_REL = 'http://schemas.openxmlformats.org/package/2006/relationships';

/** The width of the text on A4 with one-inch margins, in twentieths of a point. */
const TEXT_WIDTH = 11906 - 2 * 1440;
/** Border widths in eighths of a point. */
const THICK = 12;
const THIN = 6;

const CONTENT_TYPES = `${XML_DECLARATION}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>`;

const ROOT_RELS = `${XML_DECLARATION}<Relationships xmlns="${PACKAGE_REL}"><Relationship Id="rId1" Type="${REL}/officeDocument" Target="word/document.xml"/></Relationships>`;

const DOCUMENT_RELS = `${XML_DECLARATION}<Relationships xmlns="${PACKAGE_REL}"><Relationship Id="rId1" Type="${REL}/styles" Target="styles.xml"/></Relationships>`;

const STYLES = `${XML_DECLARATION}<w:styles xmlns:w="${W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:eastAsia="Batang" w:cs="Times New Roman"/><w:sz w:val="20"/><w:szCs w:val="20"/><w:lang w:val="en-US" w:eastAsia="ko-KR"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblCellMar><w:left w:w="80" w:type="dxa"/><w:right w:w="80" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>`;

const JC: Record<Align, string> = { left: 'left', center: 'center', right: 'right' };

/** A run of text, raised when it holds stars. */
function runs(value: TableCell | undefined): string {
  if (!value) return '';
  const text = value.text
    ? `<w:r><w:t xml:space="preserve">${escapeXml(value.text)}</w:t></w:r>`
    : '';
  const stars = value.stars
    ? `<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:t>${escapeXml(value.stars)}</w:t></w:r>`
    : '';
  return `${text}${stars}`;
}

function tableCell(
  value: TableCell | undefined,
  width: number,
  align: Align,
  rule: boolean,
): string {
  const borders = rule
    ? `<w:tcBorders><w:bottom w:val="single" w:sz="${THIN}" w:space="0" w:color="auto"/></w:tcBorders>`
    : '';
  return `<w:tc><w:tcPr><w:tcW w:w="${width}" w:type="dxa"/>${borders}<w:vAlign w:val="center"/></w:tcPr><w:p><w:pPr><w:spacing w:before="20" w:after="20"/><w:jc w:val="${JC[align]}"/></w:pPr>${runs(value)}</w:p></w:tc>`;
}

function tableXml(table: AcademicTable): string {
  const width = widthOf(table);
  const widths = columnWidths(width, TEXT_WIDTH);
  const row = (cells: readonly TableCell[], header: boolean, rule: boolean): string =>
    `<w:tr>${header ? '<w:trPr><w:tblHeader/></w:trPr>' : ''}${widths
      .map((each, column) => tableCell(cells[column], each, table.align[column] ?? 'left', rule))
      .join('')}</w:tr>`;
  const rule = (side: string, size: number): string =>
    `<w:${side} w:val="single" w:sz="${size}" w:space="0" w:color="auto"/>`;
  const none = (side: string): string => `<w:${side} w:val="nil"/>`;
  const borders = `<w:tblBorders>${rule('top', THICK)}${none('left')}${rule('bottom', THICK)}${none('right')}${none('insideH')}${none('insideV')}</w:tblBorders>`;
  return [
    `<w:tbl><w:tblPr><w:tblW w:w="${TEXT_WIDTH}" w:type="dxa"/><w:jc w:val="center"/>${borders}<w:tblLayout w:type="fixed"/></w:tblPr>`,
    `<w:tblGrid>${widths.map((each) => `<w:gridCol w:w="${each}"/>`).join('')}</w:tblGrid>`,
    ...table.head.map((cells, index) => row(cells, true, index === table.head.length - 1)),
    ...table.body.map((cells) => row(cells, false, false)),
    '</w:tbl>',
  ].join('');
}

const paragraph = (text: string, props: string, runProps = ''): string =>
  `<w:p><w:pPr>${props}</w:pPr><w:r>${runProps}<w:t xml:space="preserve">${escapeXml(text)}</w:t></w:r></w:p>`;

function documentXml(tables: readonly AcademicTable[]): string {
  const body = tables.map((table, index) =>
    [
      paragraph(
        table.caption,
        `<w:keepNext/><w:spacing w:before="${index === 0 ? 0 : 360}" w:after="120"/>`,
        '<w:rPr><w:b/></w:rPr>',
      ),
      tableXml(table),
      ...table.notes.map((note) =>
        paragraph(
          note,
          '<w:spacing w:before="60"/><w:jc w:val="both"/>',
          '<w:rPr><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr>',
        ),
      ),
    ].join(''),
  );
  const section =
    '<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>';
  return `${XML_DECLARATION}<w:document xmlns:w="${W}" xmlns:r="${REL}"><w:body>${body.join('')}${section}</w:body></w:document>`;
}

/** The `.docx` of `tables`, one after another. */
export function tablesDocx(tables: readonly AcademicTable[]): Uint8Array<ArrayBuffer> {
  return storedZip([
    { name: '[Content_Types].xml', bytes: utf8(CONTENT_TYPES) },
    { name: '_rels/.rels', bytes: utf8(ROOT_RELS) },
    { name: 'word/document.xml', bytes: utf8(documentXml(tables)) },
    { name: 'word/_rels/document.xml.rels', bytes: utf8(DOCUMENT_RELS) },
    { name: 'word/styles.xml', bytes: utf8(STYLES) },
  ]);
}

export const DOCX_TYPE = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
