/**
 * What the account settings show of where the account's personal data came
 * from (`CollectionSources.svelte`), and the address the yearly privacy notice
 * links to, which opens them at their privacy part.
 */
import type { CollectionSource } from '$lib/state/backend.ts';

/**
 * The query of the address the yearly privacy notice links to (`/?settings=privacy`,
 * `crates/server/src/app/privacy_notice.rs`): the account settings open at their
 * privacy part.
 */
const ASKED = { name: 'settings', value: 'privacy' } as const;

/** Whether the page was opened at the address of the account settings' privacy part. */
export function asksForPrivacySettings(search: string): boolean {
  return new URLSearchParams(search).get(ASKED.name) === ASKED.value;
}

/** The address without what asked for the privacy settings: told once, not on a reload. */
export function withoutPrivacySettingsAsked(url: string): string | undefined {
  const parsed = new URL(url);
  if (parsed.searchParams.get(ASKED.name) !== ASKED.value) return undefined;
  parsed.searchParams.delete(ASKED.name);
  return `${parsed.pathname}${parsed.search}${parsed.hash}`;
}

/** The host of a provider's issuer, which names the provider; none for one that is no URL. */
export function providerHost(issuer: string | null): string | undefined {
  if (!issuer) return undefined;
  try {
    return new URL(issuer).host || undefined;
  } catch {
    return undefined;
  }
}

/** A key for a source among the account's: no two are of one kind, place and time. */
export function sourceKey(source: CollectionSource): string {
  const place =
    source.kind === 'oidc'
      ? `${source.issuer ?? ''}|${source.organization ?? ''}`
      : source.kind === 'invitation'
        ? (source.organization ?? '')
        : '';
  return `${source.kind}|${place}|${source.firstAt}`;
}
