/** Helpers that work on plain text. */

/** Adds `https://` to an address that has no scheme. */
export function ensureProtocol(url: string): string {
  return /^.+:\/\//.test(url) ? url : `https://${url}`;
}

/**
 * A text in the form used for comparing without regard to case. It does not
 * depend on the language of the reader or the device: the same two texts
 * match for everyone. Compatibility forms are unified as well, so a
 * full-width `Ａ` matches `a` and Hangul typed as separate jamo matches the
 * composed syllable.
 */
export function foldCase(text: string): string {
  return text.normalize('NFKC').toLowerCase();
}
