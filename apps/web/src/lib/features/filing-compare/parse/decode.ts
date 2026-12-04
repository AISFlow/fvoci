/**
 * The text of a file's bytes: UTF-8 when they are (a byte order mark of
 * UTF-16 read as that), else the encoding the file declares (`charset=` in
 * HTML, `encoding=` in XML) when the browser knows it, else EUC-KR, in
 * which older filings of DART were saved. A file never reads as UTF-8 with
 * its letters replaced: text that is not UTF-8 is read as what it is.
 */

/** The encoding a file names in its first bytes, read as ASCII. */
function declaredEncoding(bytes: Uint8Array): string | undefined {
  const head = new TextDecoder('latin1').decode(bytes.subarray(0, 2048));
  return /(?:charset|encoding)\s*=\s*["']?([\w.:-]{2,40})/i.exec(head)?.[1];
}

/** A decoder for `label`; undefined when the browser does not know it. */
function decoderFor(label: string | undefined): TextDecoder | undefined {
  if (!label) return undefined;
  try {
    return new TextDecoder(label);
  } catch {
    return undefined;
  }
}

/** The text `bytes` hold. */
export function decodeBytes(bytes: Uint8Array): string {
  const [first, second] = bytes;
  if (first === 0xff && second === 0xfe) return new TextDecoder('utf-16le').decode(bytes);
  if (first === 0xfe && second === 0xff) return new TextDecoder('utf-16be').decode(bytes);
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    const declared = decoderFor(declaredEncoding(bytes));
    const decoder =
      declared && declared.encoding !== 'utf-8' ? declared : (decoderFor('euc-kr') ?? declared);
    return (decoder ?? new TextDecoder('utf-8')).decode(bytes);
  }
}
