/**
 * Which characters the response letter's two TeX engines can set as text.
 *
 * `pdflatex` reads UTF-8 through the font encodings it is given (T1 and
 * TS1 here), and a character neither defines stops it: "not set up for use
 * with LaTeX". PDF_TEXT is what they define in TeX Live 2026, read from
 * pdflatex's own errors over every character of the blocks a letter draws
 * on (Latin, Greek, Cyrillic, punctuation, symbols, CJK). CJK is what
 * `kotex` sets under both engines (Hangul, Hanja, kana, the CJK symbols):
 * a letter holding any of it loads `kotex`. Any other character is written
 * `\rnrchar{<it>}{<for pdflatex>}`: xelatex sets it as it is, pdflatex the
 * letter under its accents where it is one (the ễ of Nguyễn), or its code
 * point where it is not (an emoji).
 */

/** What T1 and TS1 define, beyond printable ASCII. */
const PDF_TEXT =
  /[\u00a0-\u0125\u0128-\u0137\u0139-\u013e\u0141-\u0148\u014a-\u0165\u0168-\u017e\u0192\u01c4-\u01d4\u01e2\u01e3\u01e6-\u01eb\u01f0\u01f4\u01f5\u0218-\u021b\u0232\u0233\u0237\u1e02\u1e03\u1e0d\u1e1e-\u1e21\u1e25\u1e30\u1e31\u1e37\u1e43\u1e45\u1e47\u1e5b\u1e63\u1e6d\u1e8e-\u1e91\u1e9e\u1ef2\u1ef3\u2010-\u2016\u2018-\u201a\u201c-\u201e\u2020-\u2022\u2026\u2030\u2031\u2039-\u203b\u203d\u2044\u204e\u2052\u20a1\u20a4\u20a6\u20a9\u20ab\u20ac\u20b1\u2103\u2116\u2117\u211e\u2120\u2122\u2126\u2127\u212e\u2190-\u2193\u25e6\u25ef\u266a]/u;

/**
 * What `kotex` sets: Hangul syllables and compatibility jamo, Hanja, kana, the
 * CJK symbols and full-width forms. Not the conjoining jamo (U+1100 to 11FF):
 * pdflatex has no font for them, and text is composed (NFC) before it is read.
 */
export const CJK =
  /[\u2460-\u24ff\u3000-\u30ff\u3130-\u318f\u3200-\u33ff\u4e00-\u9fff\uac00-\ud7a3\uf900-\ufaff\uff00-\uffef]/u;

/** The accent commands of T1 for the combining marks a Latin letter may carry. */
const ACCENTS: Record<string, string> = {
  '\u0300': '\\`',
  '\u0301': "\\'",
  '\u0302': '\\^',
  '\u0303': '\\~',
  '\u0304': '\\=',
  '\u0306': '\\u',
  '\u0307': '\\.',
  '\u0308': '\\"',
  '\u030a': '\\r',
  '\u030b': '\\H',
  '\u030c': '\\v',
  '\u0323': '\\d',
  '\u0327': '\\c',
  '\u0328': '\\k',
  '\u0331': '\\b',
};

/** Whether both engines set `char` as it is (`kotex` loaded for CJK). */
export function settable(char: string): boolean {
  const code = char.codePointAt(0) ?? 0;
  return (code >= 0x20 && code < 0x7f) || PDF_TEXT.test(char) || CJK.test(char);
}

/** What pdflatex sets for `char`: a Latin letter under T1's accents, or its code point. */
function forPdfTex(char: string): string {
  const [base = '', ...marks] = Array.from(char.normalize('NFD'));
  const accents = marks.map((mark) => ACCENTS[mark]);
  if (/^[A-Za-z]$/.test(base) && marks.length > 0 && accents.every(Boolean)) {
    return accents.reduce<string>((inner, accent) => `${accent ?? ''}{${inner}}`, base);
  }
  const point = (char.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, '0');
  return `\\textsf{[U+${point}]}`;
}

/** `char`, which pdflatex cannot set, as `\rnrchar`: itself for xelatex, the fallback for pdflatex. */
export const otherChar = (char: string): string => `\\rnrchar{${char}}{${forPdfTex(char)}}`;
