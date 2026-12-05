/**
 * The response letter as a Word document (`.docx`, WordprocessingML in an
 * OPC package, stored without compression): its title, its particulars, a
 * heading for each source and each item (Word's own heading styles, so the
 * navigation pane lists them), the referee's comment in a shaded paragraph
 * ruled at its left, the response after a bold "Response.", and where the
 * manuscript changed and how, the change indented. Times New Roman for
 * Latin text and Batang for Hangul, on A4 with one-inch margins.
 *
 * Every property list is written in the order the schema gives it (Word
 * refuses a paragraph whose `w:pPr` has its children out of order).
 */
import { escapeXml, utf8, XML_DECLARATION } from '$lib/logic/xml.ts';
import { storedZip } from '$lib/logic/zip-store.ts';

import {
  itemHeading,
  manuscriptLine,
  paragraphsOf,
  type Letter,
  type LetterItem,
} from './letter.ts';

const W = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const PACKAGE_REL = 'http://schemas.openxmlformats.org/package/2006/relationships';

const CONTENT_TYPES = `${XML_DECLARATION}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>`;
const ROOT_RELS = `${XML_DECLARATION}<Relationships xmlns="${PACKAGE_REL}"><Relationship Id="rId1" Type="${REL}/officeDocument" Target="word/document.xml"/></Relationships>`;
const DOCUMENT_RELS = `${XML_DECLARATION}<Relationships xmlns="${PACKAGE_REL}"><Relationship Id="rId1" Type="${REL}/styles" Target="styles.xml"/></Relationships>`;

/** A paragraph style: its id, name, what it is based on, and its paragraph and run properties. */
const style = (id: string, name: string, pPr: string, rPr: string): string =>
  `<w:style w:type="paragraph" w:styleId="${id}"><w:name w:val="${name}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr>${pPr}</w:pPr><w:rPr>${rPr}</w:rPr></w:style>`;

const STYLES = [
  XML_DECLARATION,
  `<w:styles xmlns:w="${W}">`,
  '<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:eastAsia="Batang" w:cs="Times New Roman"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US" w:eastAsia="ko-KR"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>',
  '<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>',
  style(
    'Title',
    'Title',
    '<w:spacing w:after="240"/><w:jc w:val="center"/>',
    '<w:b/><w:sz w:val="32"/><w:szCs w:val="32"/>',
  ),
  style(
    'Heading1',
    'heading 1',
    '<w:keepNext/><w:spacing w:before="360" w:after="120"/><w:outlineLvl w:val="0"/>',
    '<w:b/><w:sz w:val="26"/><w:szCs w:val="26"/>',
  ),
  style(
    'Heading2',
    'heading 2',
    '<w:keepNext/><w:spacing w:before="240" w:after="80"/><w:outlineLvl w:val="1"/>',
    '<w:b/><w:sz w:val="22"/><w:szCs w:val="22"/>',
  ),
  style(
    'RefereeComment',
    'Referee Comment',
    '<w:keepNext/><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="auto"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="F2F2F2"/><w:spacing w:after="80"/><w:ind w:left="284" w:right="284"/>',
    '<w:i/><w:iCs/><w:sz w:val="21"/><w:szCs w:val="21"/>',
  ),
  style(
    'ManuscriptChange',
    'Manuscript Change',
    '<w:spacing w:after="80"/><w:ind w:left="567"/>',
    '<w:sz w:val="20"/><w:szCs w:val="20"/>',
  ),
  '</w:styles>',
].join('');

interface RunLook {
  bold?: boolean;
  italic?: boolean;
}

/** A run of text, its lines apart by line breaks. */
function run(text: string, look: RunLook = {}): string {
  const props = `${look.bold ? '<w:b/><w:bCs/>' : ''}${look.italic ? '<w:i/><w:iCs/>' : ''}`;
  const lines = text
    .split('\n')
    .map((line) => `<w:t xml:space="preserve">${escapeXml(line)}</w:t>`)
    .join('<w:br/>');
  return `<w:r>${props ? `<w:rPr>${props}</w:rPr>` : ''}${lines}</w:r>`;
}

/** A paragraph of `runs`, of the style `styleId` (Normal when none). */
const paragraph = (runs: string, styleId?: string): string =>
  `<w:p>${styleId ? `<w:pPr><w:pStyle w:val="${styleId}"/></w:pPr>` : ''}${runs}</w:p>`;

/** The paragraphs of `text`, each of the style. */
const paragraphs = (text: string, styleId?: string, look?: RunLook): string[] =>
  paragraphsOf(text).map((one) => paragraph(run(one, look), styleId));

function itemXml(letter: Letter, item: LetterItem): string[] {
  const { words } = letter;
  const response = paragraphsOf(item.response);
  const label = run(`${words.response}. `, { bold: true });
  const said =
    response.length > 0
      ? [
          paragraph(`${label}${run(response[0] ?? '')}`),
          ...response.slice(1).map((one) => paragraph(run(one))),
        ]
      : [paragraph(`${label}${run(item.unanswered, { italic: true })}`)];
  const out = [
    paragraph(run(itemHeading(item)), 'Heading2'),
    ...paragraphs(item.comment, 'RefereeComment'),
    ...said,
  ];
  if (item.location) {
    out.push(paragraph(`${run(`${words.location}: `, { bold: true })}${run(item.location)}`));
  }
  if (item.changes.trim() !== '') {
    out.push(
      paragraph(run(`${words.changes}:`, { bold: true })),
      ...paragraphs(item.changes, 'ManuscriptChange'),
    );
  }
  return out;
}

function documentXml(letter: Letter): string {
  const { meta, words } = letter;
  const detail = (name: string, value: string): string =>
    value ? paragraph(`${run(`${name}: `, { bold: true })}${run(value)}`) : '';
  const body = [
    paragraph(run(words.title), 'Title'),
    detail(words.journal, meta.journal.trim()),
    detail(words.manuscript, manuscriptLine(meta)),
    detail(words.round, words.rounds[meta.round]),
    ...paragraphs(meta.opening),
    ...letter.groups.flatMap((group) => [
      paragraph(run(group.heading), 'Heading1'),
      ...group.items.flatMap((item) => itemXml(letter, item)),
    ]),
  ];
  const section =
    '<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>';
  return `${XML_DECLARATION}<w:document xmlns:w="${W}" xmlns:r="${REL}"><w:body>${body.join('')}${section}</w:body></w:document>`;
}

/** The `.docx` of the letter. */
export function letterDocx(letter: Letter): Uint8Array<ArrayBuffer> {
  return storedZip([
    { name: '[Content_Types].xml', bytes: utf8(CONTENT_TYPES) },
    { name: '_rels/.rels', bytes: utf8(ROOT_RELS) },
    { name: 'word/document.xml', bytes: utf8(documentXml(letter)) },
    { name: 'word/_rels/document.xml.rels', bytes: utf8(DOCUMENT_RELS) },
    { name: 'word/styles.xml', bytes: utf8(STYLES) },
  ]);
}

export const DOCX_TYPE = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
