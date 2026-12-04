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

/** Active terms/privacy links together with the operator-set policy version tags. */
export interface LegalPolicy extends LegalLinks {
  /** Active terms of service version tag; empty when unversioned. */
  termsVersion: string;
  /** Active privacy policy version tag; empty when unversioned. */
  privacyVersion: string;
}

/** Whether the active policy versions differ from what the signed-in account accepted. */
export interface ReconsentStatus {
  readonly required: boolean;
  readonly termsChanged: boolean;
  readonly privacyChanged: boolean;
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

/** Extracts safe legal links and active version tags from `getClientConfig`. */
export function legalPolicyOf(config: {
  termsUrl?: string | null;
  privacyUrl?: string | null;
  termsVersion?: string | null;
  privacyVersion?: string | null;
}): LegalPolicy {
  return {
    ...legalLinksOf(config),
    termsVersion: (config.termsVersion ?? '').trim(),
    privacyVersion: (config.privacyVersion ?? '').trim(),
  };
}

/**
 * Determines whether the signed-in user must re-consent because the server
 * configures terms/privacy links AND at least one active version tag is
 * non-empty and differs from the account's recorded accepted version.
 */
export function reconsentStatusOf(
  policy: LegalPolicy | undefined,
  accepted: { termsVersion?: string | undefined; privacyVersion?: string | undefined } | undefined,
): ReconsentStatus {
  if (!policy || !accepted || !hasLegalLinks(policy)) {
    return { required: false, termsChanged: false, privacyChanged: false };
  }
  const activeTerms = policy.termsVersion.trim();
  const activePrivacy = policy.privacyVersion.trim();
  const termsChanged = activeTerms !== '' && (accepted.termsVersion ?? '') !== activeTerms;
  const privacyChanged = activePrivacy !== '' && (accepted.privacyVersion ?? '') !== activePrivacy;
  return {
    required: termsChanged || privacyChanged,
    termsChanged,
    privacyChanged,
  };
}
