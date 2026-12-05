/**
 * A report (model.ts) as a Word document (`.docx`, WordprocessingML in an
 * OPC package): its title, the lines under it, then each part under a
 * heading of its own: the matrix of changes and the figures as tables with
 * every rule drawn and their header repeated on every page, the key changes
 * as paragraphs ruled at their left, sentences taken out struck through and
 * those written anew underlined, as a redline is. Malgun Gothic for Hangul
 * and Calibri for Latin text; A4 with margins of 2 cm.
 *
 * The package is stored without compression (`zip-store.ts`), which every
 * OPC reader opens.
 */
import { escapeXml, utf8, XML_DECLARATION } from '$lib/logic/xml.ts';
import { storedZip } from '$lib/logic/zip-store.ts';

import type { Callout, Report, ReportTable } from './model.ts';

const W = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const PACKAGE_REL = 'http://schemas.openxmlformats.org/package/2006/relationships';

/** A4 less margins of 2 cm, in twentieths of a point. */
const MARGIN = 1134;
const TEXT_WIDTH = 11906 - 2 * MARGIN;

const CONTENT_TYPES = `${XML_DECLARATION}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>`;

const ROOT_RELS = `${XML_DECLARATION}<Relationships xmlns="${PACKAGE_REL}"><Relationship Id="rId1" Type="${REL}/officeDocument" Target="word/document.xml"/></Relationships>`;

const DOCUMENT_RELS = `${XML_DECLARATION}<Relationships xmlns="${PACKAGE_REL}"><Relationship Id="rId1" Type="${REL}/styles" Target="styles.xml"/></Relationships>`;

const STYLES = `${XML_DECLARATION}<w:styles xmlns:w="${W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Malgun Gothic" w:cs="Calibri"/><w:sz w:val="20"/><w:szCs w:val="20"/><w:lang w:val="en-US" w:eastAsia="ko-KR"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="80" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="200"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/><w:szCs w:val="32"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="320" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="26"/><w:szCs w:val="26"/></w:rPr></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblCellMar><w:left w:w="80" w:type="dxa"/><w:right w:w="80" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>`;

/** A run of text, with run properties. */
const run = (text: string, props = ''): string =>
  `<w:r>${props ? `<w:rPr>${props}</w:rPr>` : ''}<w:t xml:space="preserve">${escapeXml(text)}</w:t></w:r>`;

const paragraph = (runs: string, props = ''): string =>
  `<w:p>${props ? `<w:pPr>${props}</w:pPr>` : ''}${runs}</w:p>`;

const styled = (style: string, text: string): string =>
  paragraph(run(text), `<w:pStyle w:val="${style}"/>`);

const rule = (side: string): string =>
  `<w:${side} w:val="single" w:sz="4" w:space="0" w:color="auto"/>`;

/** Widths of the columns of a table: the first two wider, as names are. */
function widthsOf(columns: number): number[] {
  const weights = Array.from({ length: columns }, (_, at) => (at < 2 ? 3 : 2));
  const total = weights.reduce((sum, weight) => sum + weight, 0);
  return weights.map((weight) => Math.floor((TEXT_WIDTH * weight) / total));
}

function tableXml(table: ReportTable): string {
  const widths = widthsOf(table.head.length);
  const cell = (text: string, width: number, header: boolean): string =>
    `<w:tc><w:tcPr><w:tcW w:w="${width}" w:type="dxa"/></w:tcPr>${paragraph(run(text, header ? '<w:b/>' : ''), '<w:spacing w:before="20" w:after="20"/>')}</w:tc>`;
  const row = (cells: readonly string[], header: boolean): string =>
    `<w:tr>${header ? '<w:trPr><w:tblHeader/></w:trPr>' : ''}${widths.map((width, at) => cell(cells[at] ?? '', width, header)).join('')}</w:tr>`;
  const borders = ['top', 'left', 'bottom', 'right', 'insideH', 'insideV'].map(rule).join('');
  return [
    `<w:tbl><w:tblPr><w:tblW w:w="${TEXT_WIDTH}" w:type="dxa"/><w:tblBorders>${borders}</w:tblBorders><w:tblLayout w:type="fixed"/></w:tblPr>`,
    `<w:tblGrid>${widths.map((width) => `<w:gridCol w:w="${width}"/>`).join('')}</w:tblGrid>`,
    row(table.head, true),
    ...table.rows.map((cells) => row(cells, false)),
    '</w:tbl>',
  ].join('');
}

/** A key change: ruled at its left, its heading and sentences struck through or underlined. */
function calloutXml(callout: Callout, marks: Report['marks']): string {
  const props = `<w:pBdr>${rule('left').replace('w:space="0"', 'w:space="8"').replace('w:sz="4"', 'w:sz="12"')}</w:pBdr><w:ind w:left="200"/>`;
  const head = run(callout.title, '<w:b/>') + (callout.signals ? run(` · ${callout.signals}`) : '');
  return [
    paragraph(head, `<w:keepNext/>${props}<w:spacing w:before="160" w:after="40"/>`),
    ...(callout.renamed
      ? [
          paragraph(
            run(`${marks.renamed}: `) +
              run(callout.renamed.from, '<w:strike/>') +
              run(' → ') +
              run(callout.renamed.to, '<w:u w:val="single"/>'),
            props,
          ),
        ]
      : []),
    ...callout.removed.map((sentence) =>
      paragraph(run(`${marks.removed}: `) + run(sentence, '<w:strike/>'), props),
    ),
    ...callout.added.map((sentence) =>
      paragraph(run(`${marks.added}: `) + run(sentence, '<w:u w:val="single"/>'), props),
    ),
  ].join('');
}

function documentXml(report: Report): string {
  const parts = [
    styled('Title', report.title),
    ...report.lines.map((line) => paragraph(run(line))),
  ];
  if (report.matrix.rows.length > 0)
    parts.push(styled('Heading1', report.headings.matrix), tableXml(report.matrix));
  parts.push(...report.matrixNotes.map((note) => paragraph(run(note, '<w:sz w:val="18"/>'))));
  if (report.callouts.length > 0) {
    parts.push(
      styled('Heading1', report.headings.callouts),
      ...report.callouts.map((callout) => calloutXml(callout, report.marks)),
    );
  }
  if (report.figures) {
    parts.push(styled('Heading1', report.headings.figures), tableXml(report.figures));
    parts.push(...report.figureNotes.map((note) => paragraph(run(note, '<w:sz w:val="18"/>'))));
  }
  const section = `<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="${MARGIN}" w:right="${MARGIN}" w:bottom="${MARGIN}" w:left="${MARGIN}" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>`;
  return `${XML_DECLARATION}<w:document xmlns:w="${W}" xmlns:r="${REL}"><w:body>${parts.join('')}${section}</w:body></w:document>`;
}

/** The `.docx` of `report`. */
export function reportDocx(report: Report): Uint8Array<ArrayBuffer> {
  return storedZip([
    { name: '[Content_Types].xml', bytes: utf8(CONTENT_TYPES) },
    { name: '_rels/.rels', bytes: utf8(ROOT_RELS) },
    { name: 'word/document.xml', bytes: utf8(documentXml(report)) },
    { name: 'word/_rels/document.xml.rels', bytes: utf8(DOCUMENT_RELS) },
    { name: 'word/styles.xml', bytes: utf8(STYLES) },
  ]);
}

export const DOCX_TYPE = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
