/**
 * The pages of the server's terms: its terms of service and its privacy
 * policy (`termsUrl`, `privacyUrl` of `getClientConfig`). The sign-in and
 * registration forms and the account settings link to them; where the server
 * names either, a registration agrees to them and says its person is 14 or
 * older.
 *
 * The server takes only an `https://` URL or a path of its own origin, written
 * with the characters of a URL (docs/configuration.md); an address that is
 * neither is not linked here either, whatever the server says.
 */

export interface LegalLinks {
  /** Where the terms of service are read. */
  terms?: string;
  /** Where the privacy policy is read. */
  privacy?: string;
}

/**
 * What RFC 3986 lets a URI hold, a character or a `%` and two hex digits: no
 * spaces, controls, backslashes, quotes, angle or curly brackets, and nothing
 * outside ASCII. Square brackets are among them, as an IPv6 host is written
 * (`https://[2001:db8::1]/terms`).
 */
const URI = /^(?:[A-Za-z0-9\-._~!$&'()*+,;=:@/?#[\]]|%[0-9A-Fa-f]{2})+$/;

/**
 * The address, if it is one the page may link to: an `https://` URL with a host
 * and no user or password before it, or a path of its origin.
 */
export function legalHref(raw: string | null | undefined): string | undefined {
  if (!raw || !URI.test(raw)) return undefined;
  if (raw.startsWith('/')) return raw.startsWith('//') ? undefined : raw;
  if (!raw.startsWith('https://')) return undefined;
  try {
    const url = new URL(raw);
    const named = url.username !== '' || url.password !== '';
    return url.protocol === 'https:' && url.hostname !== '' && !named ? raw : undefined;
  } catch {
    return undefined;
  }
}

/** The pages of a client configuration that may be linked to. */
export function legalLinksOf(config: {
  termsUrl?: string | null;
  privacyUrl?: string | null;
}): LegalLinks {
  const terms = legalHref(config.termsUrl);
  const privacy = legalHref(config.privacyUrl);
  return { ...(terms ? { terms } : {}), ...(privacy ? { privacy } : {}) };
}

/** Whether the server names a page of its terms: a registration then agrees to them. */
export function hasLegalLinks(links: LegalLinks): boolean {
  return links.terms !== undefined || links.privacy !== undefined;
}
