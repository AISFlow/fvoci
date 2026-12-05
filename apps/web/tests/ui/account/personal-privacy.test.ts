/**
 * Component tests for data-subject personal privacy controls (`PersonalPrivacySection`)
 * and policy re-consent banner (`ReconsentBanner`).
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import CollectionSources from '$lib/features/account/CollectionSources.svelte';
import {
  asksForPrivacySettings,
  withoutPrivacySettingsAsked,
} from '$lib/features/account/collection-sources.ts';
import PersonalPrivacySection from '$lib/features/account/PersonalPrivacySection.svelte';
import ReconsentBanner from '$lib/features/account/ReconsentBanner.svelte';
import { setLocale } from '$lib/i18n/paraglide/runtime.js';
import type { LegalPolicy } from '$lib/logic/legal-links.ts';
import { emptyName } from '$lib/logic/person-names.ts';
import type { CollectionNotice, PersonalDataPackage, User } from '$lib/state/backend.ts';

afterEach(() => {
  cleanup();
  void setLocale('en', { reload: false });
  vi.restoreAllMocks();
});

const SAMPLE_ME: User = {
  id: '01930000-0000-7000-8000-000000000010',
  username: 'hana',
  email: 'hana@example.test',
  displayName: '김하나',
  isAdmin: false,
  createdAt: Date.UTC(2026, 0, 15, 3, 0, 0),
  updatedAt: Date.UTC(2026, 3, 1, 0, 0, 0),
  termsVersion: '2026-01-01',
  termsAcceptedAt: Date.UTC(2026, 0, 15, 3, 0, 0),
  privacyVersion: '2026-01-01',
  privacyAcceptedAt: Date.UTC(2026, 0, 15, 3, 0, 0),
};

const SAMPLE_PACKAGE: PersonalDataPackage = {
  exportedAt: Date.UTC(2026, 3, 2, 1, 0, 0),
  account: {
    ...emptyName(),
    id: SAMPLE_ME.id,
    username: SAMPLE_ME.username,
    email: SAMPLE_ME.email,
    displayName: SAMPLE_ME.displayName,
    isAdmin: false,
    createdAt: Date.UTC(2026, 0, 15, 3, 0, 0),
    updatedAt: Date.UTC(2026, 3, 1, 0, 0, 0),
    termsVersion: '2026-01-01',
    privacyVersion: '2026-01-01',
  },
  identities: [],
  sessions: [],
  apiTokens: [],
  consents: [],
  organizations: [],
  workspaces: [],
  collectionNotice: {
    sources: [{ kind: 'direct', firstAt: Date.UTC(2026, 0, 15) }],
    suspensionRight: { law: 'pipa_article_37', privacyUrl: null, suspendedAt: null },
  },
};

/** An account invited by one organization, then tied to another's provider. */
const INVITED: CollectionNotice = {
  sources: [
    {
      kind: 'invitation',
      organization: '<b>Acme</b>',
      firstAt: Date.UTC(2026, 0, 10),
    },
    {
      kind: 'oidc',
      issuer: 'https://login.example.test/tenant',
      organization: null,
      firstAt: Date.UTC(2026, 1, 3),
    },
  ],
  suspensionRight: {
    law: 'pipa_article_37',
    privacyUrl: 'https://fvoci.example/privacy',
    suspendedAt: null,
  },
};

describe('PersonalPrivacySection', () => {
  it('displays accepted versions, exports JSON package, and shows processing suspension warning when set', async () => {
    const createUrl = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:test');
    const clickSpy = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(() => undefined);
    const exportPersonalData = vi.fn(() => Promise.resolve(SAMPLE_PACKAGE));

    render(PersonalPrivacySection, {
      props: {
        me: { ...SAMPLE_ME, processingSuspendedAt: Date.UTC(2026, 3, 1, 0, 0, 0) },
        locale: 'en',
        timeZone: 'UTC',
        exportPersonalData,
        readCollectionNotice: () => Promise.resolve(SAMPLE_PACKAGE.collectionNotice),
      },
    });

    expect(screen.getByTestId('processing-suspended-notice')).toHaveTextContent(
      'Personal data processing is suspended',
    );
    expect(screen.getByTestId('consent-terms-status')).toHaveTextContent('2026-01-01');
    expect(screen.getByTestId('consent-privacy-status')).toHaveTextContent('2026-01-01');

    await fireEvent.click(screen.getByTestId('export-personal-data'));
    await waitFor(() => {
      expect(screen.getByTestId('export-personal-data-done')).toBeInTheDocument();
    });
    expect(exportPersonalData).toHaveBeenCalledOnce();
    expect(createUrl).toHaveBeenCalledOnce();
    expect(clickSpy).toHaveBeenCalledOnce();
  });
});

describe('PersonalPrivacySection asked for by name', () => {
  it('comes into view where the yearly notice’s link opened the settings', async () => {
    const scrolled = vi.fn();
    Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', {
      value: scrolled,
      configurable: true,
    });
    render(PersonalPrivacySection, {
      props: {
        me: SAMPLE_ME,
        locale: 'en',
        timeZone: 'UTC',
        exportPersonalData: () => Promise.resolve(SAMPLE_PACKAGE),
        readCollectionNotice: () => Promise.resolve(INVITED),
        reveal: true,
      },
    });
    expect(scrolled).toHaveBeenCalledWith({ block: 'nearest' });
    expect(await screen.findAllByTestId('collection-source')).toHaveLength(2);
  });
});

describe('CollectionSources', () => {
  it('names each source, its organization or provider, since when and what for, in English', async () => {
    render(CollectionSources, {
      props: { read: () => Promise.resolve(INVITED), locale: 'en', timeZone: 'UTC' },
    });
    const sources = await screen.findAllByTestId('collection-source');
    expect(sources.map((source) => source.dataset.kind)).toEqual(['invitation', 'oidc']);
    expect(sources[0]).toHaveTextContent(
      'A person in <b>Acme</b> entered your email address to invite you.',
    );
    expect(sources[0]?.querySelector('b')).toBeNull();
    expect(sources[0]).toHaveTextContent('Since Jan 10, 2026');
    expect(sources[0]).toHaveTextContent('Used to deliver the invitation and let you in.');
    expect(sources[1]).toHaveTextContent('The sign-in provider of an organization gave');
    expect(sources[1]).toHaveTextContent('Provider: login.example.test');
    expect(screen.getByTestId('collection-suspend-right')).toHaveTextContent('Article 37');
    expect(screen.getByTestId('collection-privacy-link')).toHaveAttribute(
      'href',
      'https://fvoci.example/privacy',
    );
  });

  it('says it in Korean, sends to the operator without a policy, and reads again after a failure', async () => {
    void setLocale('ko', { reload: false });
    const read = vi
      .fn<() => Promise<CollectionNotice>>()
      .mockRejectedValueOnce(new Error('offline'))
      .mockResolvedValueOnce(SAMPLE_PACKAGE.collectionNotice);
    render(CollectionSources, { props: { read, locale: 'ko', timeZone: 'Asia/Seoul' } });
    const problem = await screen.findByTestId('collection-sources-problem');
    expect(problem).toHaveTextContent('개인정보를 받은 곳을 불러오지 못했습니다.');
    await fireEvent.click(screen.getByRole('button', { name: '다시 시도' }));
    const [source] = await screen.findAllByTestId('collection-source');
    expect(source).toHaveTextContent('계정을 만들면서 직접 입력했습니다.');
    expect(screen.getByTestId('collection-suspend-right')).toHaveTextContent(
      '이 서버의 운영자에게 요청하세요.',
    );
    expect(screen.queryByTestId('collection-privacy-link')).toBeNull();
    expect(read).toHaveBeenCalledTimes(2);
  });

  it('opens the settings at their privacy part for the yearly notice’s address, once', () => {
    expect(asksForPrivacySettings('?settings=privacy')).toBe(true);
    expect(asksForPrivacySettings('?settings=other')).toBe(false);
    expect(asksForPrivacySettings('')).toBe(false);
    expect(withoutPrivacySettingsAsked('https://fvoci.example/?settings=privacy&x=1#top')).toBe(
      '/?x=1#top',
    );
    expect(withoutPrivacySettingsAsked('https://fvoci.example/w/1')).toBeUndefined();
  });
});

describe('ReconsentBanner', () => {
  it('renders policy links in Korean and English and records re-consent on Agree', async () => {
    void setLocale('ko', { reload: false });
    const onAgree = vi.fn(() => Promise.resolve());
    const policy: LegalPolicy = {
      terms: '/terms',
      privacy: '/privacy',
      termsVersion: '2026-04-01',
      privacyVersion: '2026-04-01',
    };

    render(ReconsentBanner, {
      props: {
        policy,
        status: { required: true, termsChanged: true, privacyChanged: true },
        onAgree,
      },
    });

    const banner = screen.getByTestId('reconsent-banner');
    expect(banner).toHaveTextContent('2026-04-01');
    expect(screen.getByTestId('reconsent-terms-link')).toHaveAttribute('href', '/terms');
    expect(screen.getByTestId('reconsent-privacy-link')).toHaveAttribute('href', '/privacy');
    expect(screen.getByTestId('reconsent-agree')).toHaveTextContent('동의하기');

    await fireEvent.click(screen.getByTestId('reconsent-agree'));
    await waitFor(() => {
      expect(onAgree).toHaveBeenCalledOnce();
    });
  });

  it('blocks unsafe javascript: and data: links via defense-in-depth legalHref filtering', () => {
    const onAgree = vi.fn(() => Promise.resolve());
    const policy: LegalPolicy = {
      terms: 'javascript:alert(1)',
      privacy: 'data:text/html,<script>alert(1)</script>',
      termsVersion: '2026-05-01',
      privacyVersion: '2026-05-01',
    };

    render(ReconsentBanner, {
      props: {
        policy,
        status: { required: true, termsChanged: true, privacyChanged: true },
        onAgree,
      },
    });

    expect(screen.getByTestId('reconsent-banner')).toBeInTheDocument();
    expect(screen.queryByTestId('reconsent-terms-link')).toBeNull();
    expect(screen.queryByTestId('reconsent-privacy-link')).toBeNull();
  });
});
