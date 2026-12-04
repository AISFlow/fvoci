/**
 * Small Word and Hangul documents for the tests of the document studio: a
 * heading, a paragraph of two runs (the first bold), a table of two rows and
 * two cells, a paragraph with a tab (not edited as text) and an empty one.
 * Written with the in-memory backend's ZIP writer: every part stored.
 */
import { storedZip } from '../../src/lib/logic/zip-store.ts';

const utf8 = (text: string): Uint8Array => new TextEncoder().encode(text);

const W = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';

/** A Word document; `title` is its heading, `body` the text of its second run. */
export function wordDocument(title = 'Studio report', body = 'world'): Uint8Array<ArrayBuffer> {
  return wordDocumentOf(`<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>${title}</w:t></w:r></w:p>
<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">Hello </w:t></w:r><w:r><w:t>${body}</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p></w:tc></w:tr>
<w:tr><w:tc><w:p><w:r><w:t>A2 &amp; more</w:t></w:r></w:p></w:tc><w:tc><w:p/></w:tc></w:tr></w:tbl>
<w:p><w:r><w:t>Before</w:t></w:r><w:r><w:tab/><w:t>after tab</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Second part</w:t></w:r></w:p>
<w:p></w:p>`);
}

/** A Word document whose body is `paragraphs` (the XML of its paragraphs and tables). */
export function wordDocumentOf(paragraphs: string): Uint8Array<ArrayBuffer> {
  const document = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="${W}"><w:body>
${paragraphs}
<w:sectPr/></w:body></w:document>`;
  const styles = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="${W}"><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:pPr><w:outlineLvl w:val="1"/></w:pPr></w:style></w:styles>`;
  return storedZip([
    {
      name: '[Content_Types].xml',
      bytes: utf8(
        '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>',
      ),
    },
    {
      name: '_rels/.rels',
      bytes: utf8(
        '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
      ),
    },
    {
      name: 'word/_rels/document.xml.rels',
      bytes: utf8(
        '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>',
      ),
    },
    { name: 'word/document.xml', bytes: utf8(document) },
    { name: 'word/styles.xml', bytes: utf8(styles) },
  ]);
}

const HP = 'http://www.hancom.co.kr/hwpml/2011/paragraph';
const HS = 'http://www.hancom.co.kr/hwpml/2011/section';
const HH = 'http://www.hancom.co.kr/hwpml/2011/head';
const LAYOUT = '<hp:linesegarray><hp:lineseg textpos="0" vertpos="0"/></hp:linesegarray>';

/** A Hangul document; `title` is its heading ("개요 1"). */
export function hangulDocument(title = '보고서 제목'): Uint8Array<ArrayBuffer> {
  return hangulDocumentOf(`<hp:p id="1" paraPrIDRef="0" styleIDRef="2"><hp:run charPrIDRef="0"><hp:secPr/><hp:t>${title}</hp:t></hp:run>${LAYOUT}</hp:p>
<hp:p id="2" paraPrIDRef="0" styleIDRef="0"><hp:run charPrIDRef="1"><hp:t>굵은 </hp:t></hp:run><hp:run charPrIDRef="0"><hp:t>본문</hp:t></hp:run>${LAYOUT}</hp:p>
<hp:p id="3" paraPrIDRef="0" styleIDRef="0"><hp:run charPrIDRef="0"><hp:tbl><hp:tr><hp:tc><hp:subList><hp:p id="4" paraPrIDRef="0" styleIDRef="0"><hp:run charPrIDRef="0"><hp:t>칸 하나</hp:t></hp:run></hp:p></hp:subList></hp:tc><hp:tc><hp:subList><hp:p id="5" paraPrIDRef="0" styleIDRef="0"><hp:run charPrIDRef="0"><hp:t>칸 둘</hp:t></hp:run></hp:p></hp:subList></hp:tc></hp:tr></hp:tbl></hp:run>${LAYOUT}</hp:p>
<hp:p id="6" paraPrIDRef="0" styleIDRef="0"><hp:run charPrIDRef="0"><hp:t>탭<hp:tab/>뒤</hp:t></hp:run></hp:p>
<hp:p id="7" paraPrIDRef="0" styleIDRef="0"><hp:run charPrIDRef="0"/>${LAYOUT}</hp:p>`);
}

/**
 * A Hangul document whose section holds `paragraphs`; `hp:` is the
 * paragraph's namespace, and `namespaces` may name it under another prefix too.
 */
export function hangulDocumentOf(paragraphs: string, namespaces = ''): Uint8Array<ArrayBuffer> {
  const section = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<hs:sec xmlns:hs="${HS}" xmlns:hp="${HP}"${namespaces}>
${paragraphs}
</hs:sec>`;
  const header = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<hh:head xmlns:hh="${HH}"><hh:refList><hh:styles itemCnt="2"><hh:style id="0" type="PARA" name="바탕글" engName="Normal"/><hh:style id="2" type="PARA" name="개요 1" engName="Outline 1"/></hh:styles></hh:refList></hh:head>`;
  return storedZip([
    { name: 'mimetype', bytes: utf8('application/hwp+zip') },
    {
      name: 'Contents/content.hpf',
      bytes: utf8(
        '<?xml version="1.0" encoding="UTF-8"?><opf:package xmlns:opf="http://www.idpf.org/2007/opf/"><opf:manifest><opf:item id="header" href="Contents/header.xml" media-type="application/xml"/><opf:item id="section0" href="Contents/section0.xml" media-type="application/xml"/></opf:manifest><opf:spine><opf:itemref idref="section0"/></opf:spine></opf:package>',
      ),
    },
    { name: 'Contents/header.xml', bytes: utf8(header) },
    { name: 'Contents/section0.xml', bytes: utf8(section) },
  ]);
}
