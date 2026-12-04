/** Text in XML: the five escapes, and nothing XML 1.0 forbids (control characters, lone surrogates). */

const ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&apos;',
};

/** Whether XML 1.0 allows the code point in text. */
function allowed(code: number): boolean {
  if (code === 0x9 || code === 0xa || code === 0xd) return true;
  if (code < 0x20 || (code >= 0x7f && code <= 0x9f)) return false;
  if (code >= 0xd800 && code <= 0xdfff) return false;
  return code !== 0xfffe && code !== 0xffff;
}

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
