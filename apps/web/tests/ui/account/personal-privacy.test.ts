/**
 * Component tests for data-subject personal privacy controls (`PersonalPrivacySection`)
 * and policy re-consent banner (`ReconsentBanner`).
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import PersonalPrivacySection from '$lib/features/account/PersonalPrivacySection.svelte';
import ReconsentBanner from '$lib/features/account/ReconsentBanner.svelte';
import { setLocale } from '$lib/i18n/paraglide/runtime.js';
import type { LegalPolicy } from '$lib/logic/legal-links.ts';
import { emptyName } from '$lib/logic/person-names.ts';
import type { PersonalDataPackage, User } from '$lib/state/index.ts';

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
