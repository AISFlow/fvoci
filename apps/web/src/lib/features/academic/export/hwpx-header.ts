/**
 * The header part of an HWPX package (`Contents/header.xml`, OWPML): the
 * fonts, the borders of the three-line table, the character and paragraph
 * shapes, and the one style the section refers to. Only what the tables
 * use, by fixed identifiers (`CHAR`, `PARA`, `borderFillId`).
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

/** The character shapes: text, bold text (the caption), small text (the notes), raised text (the stars). */
export const CHAR = { text: 0, bold: 1, small: 2, raised: 3 } as const;
/** The paragraph shapes, by alignment. */
export const PARA = { justify: 0, left: 1, center: 2, right: 3 } as const;

/** A rule of a cell's edge. */
export type Rule = 'none' | 'thin' | 'thick';
const RULE_WIDTH: Record<Rule, string> = { none: '0.1 mm', thin: '0.12 mm', thick: '0.4 mm' };
const RULES: readonly Rule[] = ['none', 'thin', 'thick'];

/** The border fill of a cell with `top` and `bottom` rules (and none at its sides): 3 to 11. */
export const borderFillId = (top: Rule, bottom: Rule): number =>
  3 + RULES.indexOf(top) * 3 + RULES.indexOf(bottom);

function border(side: string, rule: Rule): string {
  const type = rule === 'none' ? 'NONE' : 'SOLID';
  return `<hh:${side}Border type="${type}" width="${RULE_WIDTH[rule]}" color="${INK}"/>`;
}

function borderFill(id: number, top: Rule, bottom: Rule): string {
  return `<hh:borderFill id="${id}" threeD="0" shadow="0" centerLine="NONE" breakCellSeparateLine="0"><hh:slash type="NONE" Crooked="0" isCounter="0"/><hh:backSlash type="NONE" Crooked="0" isCounter="0"/>${border('left', 'none')}${border('right', 'none')}${border('top', top)}${border('bottom', bottom)}<hh:diagonal type="NONE" width="0.1 mm" color="${INK}"/></hh:borderFill>`;
}

function borderFills(): string {
  const cells = RULES.flatMap((top) =>
    RULES.map((bottom) => borderFill(borderFillId(top, bottom), top, bottom)),
  );
  // 1: the page's, 2: the characters' and paragraphs', both without borders.
  const plain = [borderFill(1, 'none', 'none'), borderFill(2, 'none', 'none')];
  return `<hh:borderFills itemCnt="${plain.length + cells.length}">${[...plain, ...cells].join('')}</hh:borderFills>`;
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

function charPr(id: number, height: number, extra: { bold?: boolean; raised?: boolean }): string {
  return `<hh:charPr id="${id}" height="${height}" textColor="${INK}" shadeColor="none" useFontSpace="0" useKerning="0" symMark="NONE" borderFillIDRef="2">${perLang('fontRef', 0)}${perLang('ratio', 100)}${perLang('spacing', 0)}${perLang('relSz', 100)}${perLang('offset', 0)}${extra.bold ? '<hh:bold/>' : ''}<hh:underline type="NONE" shape="SOLID" color="${INK}"/><hh:strikeout shape="NONE" color="${INK}"/><hh:outline type="NONE"/><hh:shadow type="NONE" color="${INK}" offsetX="10" offsetY="10"/>${extra.raised ? '<hh:supscript/>' : ''}</hh:charPr>`;
}

function paraPr(id: number, horizontal: string): string {
  const margin = (unit: string) =>
    `<hh:margin><hc:intent value="0" unit="${unit}"/><hc:left value="0" unit="${unit}"/><hc:right value="0" unit="${unit}"/><hc:prev value="0" unit="${unit}"/><hc:next value="0" unit="${unit}"/></hh:margin><hh:lineSpacing type="PERCENT" value="130" unit="${unit}"/>`;
  return `<hh:paraPr id="${id}" tabPrIDRef="0" condense="0" fontLineHeight="0" snapToGrid="1" suppressLineNumbers="0" checked="0"><hh:align horizontal="${horizontal}" vertical="BASELINE"/><hh:heading type="NONE" idRef="0" level="0"/><hh:breakSetting breakLatinWord="KEEP_WORD" breakNonLatinWord="KEEP_WORD" widowOrphan="0" keepWithNext="0" keepLines="0" pageBreakBefore="0" lineWrap="BREAK"/><hh:autoSpacing eAsianEng="0" eAsianNum="0"/><hp:switch><hp:case hp:required-namespace="http://www.hancom.co.kr/hwpml/2016/HwpUnitChar">${margin('HWPUNIT')}</hp:case><hp:default>${margin('HWPUNIT')}</hp:default></hp:switch><hh:border borderFillIDRef="2" offsetLeft="0" offsetRight="0" offsetTop="0" offsetBottom="0" connect="0" ignoreMargin="0"/></hh:paraPr>`;
}

export function headerXml(): string {
  const chars = [
    charPr(CHAR.text, 1000, {}),
    charPr(CHAR.bold, 1000, { bold: true }),
    charPr(CHAR.small, 900, {}),
    charPr(CHAR.raised, 1000, { raised: true }),
  ];
  const paras = [
    paraPr(PARA.justify, 'JUSTIFY'),
    paraPr(PARA.left, 'LEFT'),
    paraPr(PARA.center, 'CENTER'),
    paraPr(PARA.right, 'RIGHT'),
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
