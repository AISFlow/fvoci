/**
 * Which addresses of the pages of the server's terms the page links to
 * (lib/logic/legal-links.ts): an `https://` URL with a host, or a path of its
 * own origin, written with the characters of a URL; nothing that would lead
 * elsewhere than it says, run script, or be read otherwise than it is written,
 * whatever the server says.
 */
import { describe, expect, it } from 'vitest';

import { hasLegalLinks, legalHref, legalLinksOf } from '$lib/logic/legal-links.ts';

describe('the addresses of the pages of the terms', () => {
  it('takes an https URL or a path of the origin as it is written', () => {
    for (const raw of [
      'https://fvoci.com/terms',
      'https://legal.fvoci.com:8443/privacy?lang=ko#s2',
      'https://fvoci.com/%EC%95%BD%EA%B4%80',
      'https://[2001:db8::1]/terms',
      '/terms',
      '/',
    ]) {
      expect(legalHref(raw), raw).toBe(raw);
    }
  });

  it('takes nothing else', () => {
    for (const raw of [
      undefined,
      null,
      '',
      'http://fvoci.com/terms',
      'javascript:alert(1)',
      'JAVASCRIPT:alert(1)',
      'data:text/html,<b>x</b>',
      'HTTPS://fvoci.com/terms',
      'https://',
      'https://user@evil.example/',
      'https://:secret@evil.example/',
      'https://user:secret@evil.example/',
      'https://fvoci.com/{terms}',
      '//evil.example/terms',
      '/\\evil.example',
      'terms',
      ' /terms',
      '/terms ',
      '/terms\n',
      '/te rms',
      '/약관',
      '/terms"x',
      '/terms<x>',
      '/terms%ZZ',
    ]) {
      expect(legalHref(raw), JSON.stringify(raw)).toBeUndefined();
    }
  });

  it('reads the pages of a client configuration, leaving out what is no page', () => {
    expect(legalLinksOf({ termsUrl: null, privacyUrl: null })).toEqual({});
    expect(legalLinksOf({ termsUrl: '/terms', privacyUrl: 'javascript:alert(1)' })).toEqual({
      terms: '/terms',
    });
    expect(
      legalLinksOf({ termsUrl: 'https://fvoci.com/terms', privacyUrl: 'https://fvoci.com/p' }),
    ).toEqual({ terms: 'https://fvoci.com/terms', privacy: 'https://fvoci.com/p' });
    expect(hasLegalLinks({})).toBe(false);
    expect(hasLegalLinks({ privacy: '/p' })).toBe(true);
  });
});
