/**
 * The header part of the response letter's HWPX package
 * (`Contents/header.xml`, OWPML): its fonts, the borders of the summary
 * table (a ruled grid, the header row shaded), its character shapes and
 * paragraph shapes, and the one style the section refers to; each by a
 * fixed identifier (`CHAR`, `PARA`, `FILL`).
 */
import { XML_DECLARATION } from '$lib/logic/xml.ts';

export const OWPML_NAMESPACES = [
  'xmlns:ha="http://www.hancom.co.kr/hwpml/2011/app"',
  'xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph"',
  'xmlns:hp10="http://www.hancom.co.kr/hwpml/2016/paragraph"',
  'xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section"',
  'xmlns:hc="http://www.hancom.co.kr/hwpml/2011/core"',
  'xmlns:hh="http://www.hancom.co.kr/hwpml/2011/head"',
  'xmlns:hhs="http://www.hancom.co.kr/hwpml/2011/history"',
  'xmlns:hm="http://www.hancom.co.kr/hwpml/2011/master-page"',
  'xmlns:hpf="http://www.hancom.co.kr/schema/2011/hpf"',
  'xmlns:dc="http://purl.org/dc/elements/1.1/"',
  'xmlns:opf="http://www.idpf.org/2007/opf/"',
  'xmlns:ooxmlchart="http://www.hancom.co.kr/hwpml/2016/ooxmlchart"',
  'xmlns:hwpunitchar="http://www.hancom.co.kr/hwpml/2016/HwpUnitChar"',
  'xmlns:epub="http://www.idpf.org/2007/ops"',
  'xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0"',
].join(' ');

/** A colour as OWPML writes it (`#RRGGBB`), from its number. */
export const owpmlColor = (rgb: number): string =>
  `#${rgb.toString(16).padStart(6, '0').toUpperCase()}`;

/** The ink of every rule and letter: black. */
export const INK = owpmlColor(0);
/** The shade of the summary table's header row: a light grey. */
const SHADE = owpmlColor(0xd9d9d9);
const HATCH = owpmlColor(0x999999);

/** The character shapes: text, bold, the title, small text, italic text. */
export const CHAR = { text: 0, bold: 1, title: 2, small: 3, italic: 4 } as const;
/** The paragraph shapes: justified body text, left, centred, and centred with room after (the title). */
export const PARA = { justify: 0, left: 1, center: 2, title: 3 } as const;
/** The border fills: 1 the page's, 2 characters' and paragraphs', 3 a cell, 4 a header cell. */
export const FILL = { page: 1, plain: 2, cell: 3, head: 4 } as const;

function borderFill(id: number, ruled: boolean, shaded: boolean): string {
  const side = (name: string): string =>
    `<hh:${name}Border type="${ruled ? 'SOLID' : 'NONE'}" width="${ruled ? '0.12 mm' : '0.1 mm'}" color="${INK}"/>`;
  const fill = shaded
    ? `<hc:fillBrush><hc:winBrush faceColor="${SHADE}" hatchColor="${HATCH}" alpha="0"/></hc:fillBrush>`
    : '';
  return `<hh:borderFill id="${id}" threeD="0" shadow="0" centerLine="NONE" breakCellSeparateLine="0"><hh:slash type="NONE" Crooked="0" isCounter="0"/><hh:backSlash type="NONE" Crooked="0" isCounter="0"/>${side('left')}${side('right')}${side('top')}${side('bottom')}<hh:diagonal type="NONE" width="0.1 mm" color="${INK}"/>${fill}</hh:borderFill>`;
}

const LANGS = ['HANGUL', 'LATIN', 'HANJA', 'JAPANESE', 'OTHER', 'SYMBOL', 'USER'];

function fontfaces(): string {
  const face = (lang: string): string => {
    const name = lang === 'LATIN' ? 'Times New Roman' : '함초롬바탕';
    return `<hh:fontface lang="${lang}" fontCnt="1"><hh:font id="0" face="${name}" type="TTF" isEmbedded="0"><hh:typeInfo familyType="FCAT_MYUNGJO" weight="6" proportion="4" contrast="0" strokeVariation="1" armStyle="1" letterform="1" midline="1" xHeight="1"/></hh:font></hh:fontface>`;
  };
  return `<hh:fontfaces itemCnt="${LANGS.length}">${LANGS.map(face).join('')}</hh:fontfaces>`;
}

const perLang = (name: string, value: number): string =>
  `<hh:${name} hangul="${value}" latin="${value}" hanja="${value}" japanese="${value}" other="${value}" symbol="${value}" user="${value}"/>`;

function charPr(id: number, height: number, look: { bold?: boolean; italic?: boolean }): string {
  return `<hh:charPr id="${id}" height="${height}" textColor="${INK}" shadeColor="none" useFontSpace="0" useKerning="0" symMark="NONE" borderFillIDRef="${FILL.plain}">${perLang('fontRef', 0)}${perLang('ratio', 100)}${perLang('spacing', 0)}${perLang('relSz', 100)}${perLang('offset', 0)}${look.italic ? '<hh:italic/>' : ''}${look.bold ? '<hh:bold/>' : ''}<hh:underline type="NONE" shape="SOLID" color="${INK}"/><hh:strikeout shape="NONE" color="${INK}"/><hh:outline type="NONE"/><hh:shadow type="NONE" color="${INK}" offsetX="10" offsetY="10"/></hh:charPr>`;
}

function paraPr(id: number, horizontal: string, after: number): string {
  const margin = (unit: string) =>
    `<hh:margin><hc:intent value="0" unit="${unit}"/><hc:left value="0" unit="${unit}"/><hc:right value="0" unit="${unit}"/><hc:prev value="0" unit="${unit}"/><hc:next value="${after}" unit="${unit}"/></hh:margin><hh:lineSpacing type="PERCENT" value="150" unit="${unit}"/>`;
  return `<hh:paraPr id="${id}" tabPrIDRef="0" condense="0" fontLineHeight="0" snapToGrid="1" suppressLineNumbers="0" checked="0"><hh:align horizontal="${horizontal}" vertical="BASELINE"/><hh:heading type="NONE" idRef="0" level="0"/><hh:breakSetting breakLatinWord="KEEP_WORD" breakNonLatinWord="KEEP_WORD" widowOrphan="0" keepWithNext="0" keepLines="0" pageBreakBefore="0" lineWrap="BREAK"/><hh:autoSpacing eAsianEng="0" eAsianNum="0"/><hp:switch><hp:case hp:required-namespace="http://www.hancom.co.kr/hwpml/2016/HwpUnitChar">${margin('HWPUNIT')}</hp:case><hp:default>${margin('HWPUNIT')}</hp:default></hp:switch><hh:border borderFillIDRef="${FILL.plain}" offsetLeft="0" offsetRight="0" offsetTop="0" offsetBottom="0" connect="0" ignoreMargin="0"/></hh:paraPr>`;
}

export function headerXml(): string {
  const chars = [
    charPr(CHAR.text, 1000, {}),
    charPr(CHAR.bold, 1000, { bold: true }),
    charPr(CHAR.title, 1600, { bold: true }),
    charPr(CHAR.small, 900, {}),
    charPr(CHAR.italic, 1000, { italic: true }),
  ];
  const paras = [
    paraPr(PARA.justify, 'JUSTIFY', 0),
    paraPr(PARA.left, 'LEFT', 0),
    paraPr(PARA.center, 'CENTER', 0),
    paraPr(PARA.title, 'CENTER', 1200),
  ];
  const fills = [
    borderFill(FILL.page, false, false),
    borderFill(FILL.plain, false, false),
    borderFill(FILL.cell, true, false),
    borderFill(FILL.head, true, true),
  ];
  return [
    XML_DECLARATION,
    `<hh:head ${OWPML_NAMESPACES} version="1.2" secCnt="1">`,
    '<hh:beginNum page="1" footnote="1" endnote="1" pic="1" tbl="1" equation="1"/>',
    '<hh:refList>',
    fontfaces(),
    `<hh:borderFills itemCnt="${fills.length}">${fills.join('')}</hh:borderFills>`,
    `<hh:charProperties itemCnt="${chars.length}">${chars.join('')}</hh:charProperties>`,
    '<hh:tabProperties itemCnt="1"><hh:tabPr id="0" autoTabLeft="0" autoTabRight="0"/></hh:tabProperties>',
    `<hh:paraProperties itemCnt="${paras.length}">${paras.join('')}</hh:paraProperties>`,
    '<hh:styles itemCnt="1"><hh:style id="0" type="PARA" name="바탕글" engName="Normal" paraPrIDRef="0" charPrIDRef="0" nextStyleIDRef="0" langID="1042" lockForm="0"/></hh:styles>',
    '</hh:refList>',
    '<hh:compatibleDocument targetProgram="HWP201X"><hh:layoutCompatibility/></hh:compatibleDocument>',
    '<hh:docOption><hh:linkinfo path="" pageInherit="0" footnoteInherit="0"/></hh:docOption>',
    '<hh:trackchageConfig flags="56"/>',
    '</hh:head>',
  ].join('');
}
