/**
 * The header part of the report's HWPX package (`Contents/header.xml`,
 * OWPML): its fonts (함초롬돋움 for Hangul, Arial for Latin text), the
 * borders of its tables (every rule drawn), and the character and paragraph
 * shapes its section uses, by fixed identifiers (`CHAR`, `PARA`, `FILL`).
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

/** The ink of every rule and letter: black, as OWPML writes a colour (`#RRGGBB`). */
export const INK = `#${(0).toString(16).padStart(6, '0')}`;

/** The character shapes: text, bold, the title, a heading, small text, struck through, underlined. */
export const CHAR = {
  text: 0,
  bold: 1,
  title: 2,
  heading: 3,
  small: 4,
  struck: 5,
  underlined: 6,
} as const;
/** The paragraph shapes: justified, left, and ruled at the left (a key change). */
export const PARA = { justify: 0, left: 1, ruled: 2 } as const;
/** The border fills: the page's, none (for characters and paragraphs), a cell's, a key change's. */
export const FILL = { page: 1, none: 2, cell: 3, ruled: 4 } as const;

type Side = 'left' | 'right' | 'top' | 'bottom';

function borderFill(id: number, drawn: readonly Side[]): string {
  const border = (side: Side): string =>
    drawn.includes(side)
      ? `<hh:${side}Border type="SOLID" width="${side === 'left' && id === FILL.ruled ? '0.4 mm' : '0.12 mm'}" color="${INK}"/>`
      : `<hh:${side}Border type="NONE" width="0.1 mm" color="${INK}"/>`;
  const sides: Side[] = ['left', 'right', 'top', 'bottom'];
  return `<hh:borderFill id="${id}" threeD="0" shadow="0" centerLine="NONE" breakCellSeparateLine="0"><hh:slash type="NONE" Crooked="0" isCounter="0"/><hh:backSlash type="NONE" Crooked="0" isCounter="0"/>${sides.map(border).join('')}<hh:diagonal type="NONE" width="0.1 mm" color="${INK}"/></hh:borderFill>`;
}

function borderFills(): string {
  const fills = [
    borderFill(FILL.page, []),
    borderFill(FILL.none, []),
    borderFill(FILL.cell, ['left', 'right', 'top', 'bottom']),
    borderFill(FILL.ruled, ['left']),
  ];
  return `<hh:borderFills itemCnt="${fills.length}">${fills.join('')}</hh:borderFills>`;
}

const LANGS = ['HANGUL', 'LATIN', 'HANJA', 'JAPANESE', 'OTHER', 'SYMBOL', 'USER'];

function fontfaces(): string {
  const face = (lang: string): string => {
    const name = lang === 'LATIN' ? 'Arial' : '함초롬돋움';
    return `<hh:fontface lang="${lang}" fontCnt="1"><hh:font id="0" face="${name}" type="TTF" isEmbedded="0"><hh:typeInfo familyType="FCAT_GOTHIC" weight="6" proportion="4" contrast="0" strokeVariation="1" armStyle="1" letterform="1" midline="1" xHeight="1"/></hh:font></hh:fontface>`;
  };
  return `<hh:fontfaces itemCnt="${LANGS.length}">${LANGS.map(face).join('')}</hh:fontfaces>`;
}

const perLang = (name: string, value: number): string =>
  `<hh:${name} hangul="${value}" latin="${value}" hanja="${value}" japanese="${value}" other="${value}" symbol="${value}" user="${value}"/>`;

interface Look {
  bold?: boolean;
  struck?: boolean;
  underlined?: boolean;
}

function charPr(id: number, height: number, look: Look): string {
  const underline = look.underlined ? 'BOTTOM' : 'NONE';
  const strike = look.struck ? 'SOLID' : 'NONE';
  return `<hh:charPr id="${id}" height="${height}" textColor="${INK}" shadeColor="none" useFontSpace="0" useKerning="0" symMark="NONE" borderFillIDRef="${FILL.none}">${perLang('fontRef', 0)}${perLang('ratio', 100)}${perLang('spacing', 0)}${perLang('relSz', 100)}${perLang('offset', 0)}${look.bold ? '<hh:bold/>' : ''}<hh:underline type="${underline}" shape="SOLID" color="${INK}"/><hh:strikeout shape="${strike}" color="${INK}"/><hh:outline type="NONE"/><hh:shadow type="NONE" color="${INK}" offsetX="10" offsetY="10"/></hh:charPr>`;
}

function paraPr(id: number, horizontal: string, left: number, fill: number): string {
  const margin = (unit: string) =>
    `<hh:margin><hc:intent value="0" unit="${unit}"/><hc:left value="${left}" unit="${unit}"/><hc:right value="0" unit="${unit}"/><hc:prev value="0" unit="${unit}"/><hc:next value="200" unit="${unit}"/></hh:margin><hh:lineSpacing type="PERCENT" value="150" unit="${unit}"/>`;
  return `<hh:paraPr id="${id}" tabPrIDRef="0" condense="0" fontLineHeight="0" snapToGrid="1" suppressLineNumbers="0" checked="0"><hh:align horizontal="${horizontal}" vertical="BASELINE"/><hh:heading type="NONE" idRef="0" level="0"/><hh:breakSetting breakLatinWord="KEEP_WORD" breakNonLatinWord="KEEP_WORD" widowOrphan="0" keepWithNext="0" keepLines="0" pageBreakBefore="0" lineWrap="BREAK"/><hh:autoSpacing eAsianEng="0" eAsianNum="0"/><hp:switch><hp:case hp:required-namespace="http://www.hancom.co.kr/hwpml/2016/HwpUnitChar">${margin('HWPUNIT')}</hp:case><hp:default>${margin('HWPUNIT')}</hp:default></hp:switch><hh:border borderFillIDRef="${fill}" offsetLeft="400" offsetRight="0" offsetTop="0" offsetBottom="0" connect="1" ignoreMargin="0"/></hh:paraPr>`;
}

export function headerXml(): string {
  const chars = [
    charPr(CHAR.text, 1000, {}),
    charPr(CHAR.bold, 1000, { bold: true }),
    charPr(CHAR.title, 1600, { bold: true }),
    charPr(CHAR.heading, 1300, { bold: true }),
    charPr(CHAR.small, 900, {}),
    charPr(CHAR.struck, 1000, { struck: true }),
    charPr(CHAR.underlined, 1000, { underlined: true }),
  ];
  const paras = [
    paraPr(PARA.justify, 'JUSTIFY', 0, FILL.none),
    paraPr(PARA.left, 'LEFT', 0, FILL.none),
    paraPr(PARA.ruled, 'JUSTIFY', 800, FILL.ruled),
  ];
  return [
    XML_DECLARATION,
    `<hh:head ${OWPML_NAMESPACES} version="1.2" secCnt="1">`,
    '<hh:beginNum page="1" footnote="1" endnote="1" pic="1" tbl="1" equation="1"/>',
    '<hh:refList>',
    fontfaces(),
    borderFills(),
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
