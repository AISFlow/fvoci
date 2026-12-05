/**
 * Text written into the XML parts of the files the app makes or edits (Word,
 * Hangul): the five escapes, and nothing XML 1.0 forbids (the control
 * characters below U+0020 but tab, line feed and return, lone surrogates,
 * U+FFFE/U+FFFF). DEL and the C1 controls (U+007F–U+009F) it allows: a NEL
 * in a title stays.
 */

const ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&apos;',
};

/** Whether a part may hold the code point in text: none below U+0020 but tab, line feed and return. */
function allowed(code: number): boolean {
  if (code === 0x9 || code === 0xa || code === 0xd) return true;
  if (code < 0x20) return false;
  if (code >= 0xd800 && code <= 0xdfff) return false;
  return code !== 0xfffe && code !== 0xffff;
}

/** `text` as it reads inside an element or an attribute's quotes; what XML cannot hold is left out. */
export function escapeXml(text: string): string {
  let out = '';
  // By code point: a lone surrogate comes as one of its own and is dropped.
  for (const char of text) {
    if (allowed(char.codePointAt(0) ?? 0)) out += ESCAPES[char] ?? char;
  }
  return out;
}

/** The declaration every part starts with. */
export const XML_DECLARATION = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';

/** UTF-8 bytes of a part. */
export const utf8 = (text: string): Uint8Array => new TextEncoder().encode(text);
