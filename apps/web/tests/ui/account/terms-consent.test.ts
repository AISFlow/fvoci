/**
 * The pages of the server's terms on the sign-in page and on the page of an
 * invitation: linked where the server names them, each in a tab of its own
 * that is told nothing of the page; and agreed to by a registration, which is
 * not sent without the box checked that says its person is 14 or older and
 * agrees: the box then says why, and has the focus. The pages are read again
 * as a registration is sent, and a password changed meanwhile is held to its
 * confirmation once more. A server that names none asks for nothing, and its
 * forms are as they were.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { setLocale } from '$lib/i18n/paraglide/runtime.js';
import InvitePage from '$lib/features/account/InvitePage.svelte';
import SignInPage from '$lib/features/account/SignInPage.svelte';
import type { LegalLinks } from '$lib/logic/legal-links.ts';
import { BackendError, type Registration } from '$lib/state/backend.ts';

afterEach(() => {
  cleanup();
  void setLocale('en', { reload: false });
});

const BOTH: LegalLinks = { terms: 'https://fvoci.example/terms', privacy: '/privacy' };
const AGREE = 'I am 14 or older, and I agree to the Terms of Service and the Privacy Policy.';
const REQUIRED = 'To create an account, confirm that you are 14 or older and that you agree.';

async function fill(label: RegExp, value: string): Promise<void> {
  await fireEvent.input(screen.getByLabelText(label), { target: { value } });
}

/** The sign-in page, its registration form shown and filled in. */
async function registering(legalOf?: () => Promise<LegalLinks>) {
  const onRegister = vi.fn((_registration: Registration) => Promise.resolve('made' as const));
  const onSignIn = vi.fn(() => Promise.resolve());
  render(SignInPage, {
    props: {
      onSignIn,
      onRegister,
      optionsOf: () => Promise.resolve({ registrationOpen: true }),
      ...(legalOf ? { legalOf } : {}),
    },
  });
  await fireEvent.click(await screen.findByRole('button', { name: 'New here? Create an account' }));
  await fill(/email/i, 'grace@example.test');
  await fill(/^password$/i, 'a long password');
  await fill(/^confirm password$/i, 'a long password');
  return { onRegister, onSignIn };
}

describe('the pages of the terms on the sign-in page', () => {
  it('a server that names none shows no link and no box, and an account is made as before', async () => {
    for (const legalOf of [undefined, () => Promise.resolve({})]) {
      const { onRegister } = await registering(legalOf);
      expect(screen.queryByTestId('terms-consent')).toBeNull();
      expect(screen.queryByTestId('legal-links')).toBeNull();
      await fireEvent.submit(screen.getByTestId('register-form'));
      await waitFor(() => {
        expect(onRegister).toHaveBeenCalledOnce();
      });
      cleanup();
    }
  });

  it('links each page in a tab of its own, which is told nothing of the page, in either form', async () => {
    render(SignInPage, {
      props: {
        onSignIn: vi.fn(() => Promise.resolve()),
        onRegister: vi.fn(() => Promise.resolve('made' as const)),
        optionsOf: () => Promise.resolve({ registrationOpen: true }),
        legalOf: () => Promise.resolve(BOTH),
      },
    });
    const nav = await screen.findByRole('navigation', { name: 'Terms and policies' });
    const terms = screen.getByRole('link', { name: /Terms of Service/ });
    const privacy = screen.getByRole('link', { name: /Privacy Policy/ });
    expect(nav).toContainElement(terms);
    for (const [link, href] of [
      [terms, BOTH.terms],
      [privacy, BOTH.privacy],
    ] as const) {
      expect(link).toHaveAttribute('href', href);
      expect(link).toHaveAttribute('target', '_blank');
      expect(link).toHaveAttribute('rel', 'noopener noreferrer');
      expect(link).toHaveTextContent('(opens in a new tab)');
    }
    // Signing in agrees to nothing.
    expect(screen.queryByTestId('terms-consent')).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'New here? Create an account' }));
    expect(screen.getByRole('link', { name: /Terms of Service/ })).toBeInTheDocument();
  });

  it('sends no registration without the box checked: says why beside it, and moves the focus there', async () => {
    const { onRegister, onSignIn } = await registering(() => Promise.resolve(BOTH));
    const box = await screen.findByRole('checkbox', { name: AGREE });
    // Required to a screen reader, without the browser's own bubble.
    expect(box).toHaveAttribute('aria-required', 'true');
    expect(box).not.toHaveAttribute('required');
    await fireEvent.submit(screen.getByTestId('register-form'));
    const said = await screen.findByTestId('problem-consent');
    expect(said).toHaveTextContent(REQUIRED);
    expect(said).toHaveAttribute('role', 'alert');
    await waitFor(() => {
      expect(box).toHaveFocus();
    });
    expect(box).toHaveAttribute('aria-invalid', 'true');
    expect(box).toHaveAttribute('aria-describedby', said.id);
    expect(onRegister).not.toHaveBeenCalled();

    await fireEvent.click(box);
    expect(screen.queryByTestId('problem-consent')).toBeNull();
    expect(box).not.toHaveAttribute('aria-invalid');
    await fireEvent.submit(screen.getByTestId('register-form'));
    await waitFor(() => {
      expect(onSignIn).toHaveBeenCalledOnce();
    });
    expect(onRegister).toHaveBeenCalledOnce();
  });

  it('names only the page the server names, in either language', async () => {
    await registering(() => Promise.resolve({ terms: '/terms' }));
    expect(
      await screen.findByRole('checkbox', {
        name: 'I am 14 or older, and I agree to the Terms of Service.',
      }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /Privacy Policy/ })).toBeNull();
    cleanup();

    void setLocale('ko', { reload: false });
    await registeringKo(() => Promise.resolve({ privacy: '/privacy' }));
    expect(
      await screen.findByRole('checkbox', {
        name: '만 14세 이상이며 개인정보 처리방침에 동의합니다.',
      }),
    ).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /개인정보 처리방침/ })).toBeInTheDocument();
    cleanup();
    await registeringKo(() => Promise.resolve(BOTH));
    expect(
      await screen.findByRole('checkbox', {
        name: '만 14세 이상이며 이용약관 및 개인정보 처리방침에 동의합니다.',
      }),
    ).toBeInTheDocument();
    await fireEvent.submit(screen.getByTestId('register-form'));
    expect(await screen.findByTestId('problem-consent')).toHaveTextContent(
      '계정을 만들려면 만 14세 이상인지 확인하고 동의해 주세요.',
    );
  });

  it('reads the pages again as a registration is sent: none is sent while they cannot be read', async () => {
    const legalOf = vi
      .fn<() => Promise<LegalLinks>>()
      .mockRejectedValueOnce(new BackendError(0, { detail: 'offline' }))
      .mockRejectedValueOnce(new BackendError(0, { detail: 'offline' }))
      .mockResolvedValue(BOTH);
    const { onRegister } = await registering(legalOf);
    // Read as the form opened, and failed: no box yet.
    expect(screen.queryByTestId('terms-consent')).toBeNull();
    await fireEvent.submit(screen.getByTestId('register-form'));
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(onRegister).not.toHaveBeenCalled();
    // Read now: the box, which the registration waits for.
    await fireEvent.submit(screen.getByTestId('register-form'));
    const box = await screen.findByRole('checkbox', { name: AGREE });
    await waitFor(() => {
      expect(box).toHaveFocus();
    });
    expect(onRegister).not.toHaveBeenCalled();
    expect(legalOf).toHaveBeenCalledTimes(3);
  });
});

/** As `registering`, with the labels of the Korean form. */
async function registeringKo(legalOf: () => Promise<LegalLinks>) {
  render(SignInPage, {
    props: {
      onSignIn: vi.fn(() => Promise.resolve()),
      onRegister: vi.fn(() => Promise.resolve('made' as const)),
      optionsOf: () => Promise.resolve({ registrationOpen: true }),
      legalOf,
    },
  });
  await fireEvent.click(await screen.findByRole('button', { name: '처음인가요? 계정 만들기' }));
}

describe('the pages of the terms on the page of an invitation', () => {
  function invited(legalOf: () => Promise<LegalLinks>) {
    const accept = vi.fn(() => Promise.resolve({ workspaceId: 'w1' }));
    const onJoined = vi.fn();
    render(InvitePage, {
      props: {
        token: 'the-token',
        signedInAs: undefined,
        preview: () =>
          Promise.resolve({ workspaceName: 'Acme', inviterName: 'Ada', ssoRequired: false }),
        accept,
        onSignIn: vi.fn(() => Promise.resolve()),
        onJoined,
        onSessionEnded: vi.fn(),
        onSso: vi.fn(() => Promise.resolve()),
        homeHref: '/',
        legalOf,
      },
    });
    return { accept, onJoined };
  }

  it('makes no account without the box checked, and links the pages', async () => {
    const { accept, onJoined } = invited(() => Promise.resolve(BOTH));
    await screen.findByTestId('invite-summary');
    expect(await screen.findByRole('link', { name: /Terms of Service/ })).toHaveAttribute(
      'target',
      '_blank',
    );
    await fill(/email/i, 'grace@example.test');
    await fill(/^password$/i, 'a long password');
    await fill(/^confirm password$/i, 'a long password');
    await fireEvent.click(screen.getByRole('button', { name: 'Create account and join' }));
    expect(await screen.findByTestId('problem-consent')).toHaveTextContent(REQUIRED);
    const box = screen.getByRole('checkbox', { name: AGREE });
    await waitFor(() => {
      expect(box).toHaveFocus();
    });
    expect(accept).not.toHaveBeenCalled();

    await fireEvent.click(box);
    await fireEvent.click(screen.getByRole('button', { name: 'Create account and join' }));
    await waitFor(() => {
      expect(onJoined).toHaveBeenCalledOnce();
    });
    expect(accept).toHaveBeenCalledOnce();
  });

  it('asks for no agreement to sign in with an account one has', async () => {
    invited(() => Promise.resolve(BOTH));
    await screen.findByTestId('terms-consent');
    await fireEvent.click(screen.getByRole('button', { name: 'Have an account? Sign in' }));
    expect(screen.queryByTestId('terms-consent')).toBeNull();
    expect(screen.getByRole('link', { name: /Privacy Policy/ })).toBeInTheDocument();
  });
});

describe('a password changed while the pages are read again as a registration is sent', () => {
  /** Reads the pages as the form opens; the second reading waits for `release`. */
  function slowSecondReading() {
    let release: (links: LegalLinks) => void = () => undefined;
    const legalOf = vi
      .fn<() => Promise<LegalLinks>>()
      .mockResolvedValueOnce(BOTH)
      .mockImplementationOnce(
        () =>
          new Promise<LegalLinks>((resolve) => {
            release = resolve;
          }),
      )
      .mockResolvedValue(BOTH);
    return {
      legalOf,
      release: () => {
        release(BOTH);
      },
    };
  }

  /** Changes the password once the reading is under way, then lets it end. */
  async function changedMeanwhile(legalOf: () => unknown, release: () => void): Promise<void> {
    await waitFor(() => {
      expect(legalOf).toHaveBeenCalledTimes(2);
    });
    await fill(/^password$/i, 'another long password');
    // Told while it is typed, and not yet as what stops the registration.
    const mismatch = screen.getByTestId('problem-password-confirm');
    expect(mismatch).toHaveTextContent('Passwords do not match.');
    expect(mismatch).not.toHaveAttribute('role');
    release();
    await waitFor(() => {
      expect(screen.getByTestId('problem-password-confirm')).toHaveAttribute('role', 'alert');
    });
    await waitFor(() => {
      expect(screen.getByLabelText(/^confirm password$/i)).toHaveFocus();
    });
  }

  it('sends no registration from the sign-in page', async () => {
    const { legalOf, release } = slowSecondReading();
    const { onRegister } = await registering(legalOf);
    await fireEvent.click(await screen.findByRole('checkbox', { name: AGREE }));
    await fireEvent.submit(screen.getByTestId('register-form'));
    await changedMeanwhile(legalOf, release);
    expect(onRegister).not.toHaveBeenCalled();
  });

  it('makes no account from the page of an invitation', async () => {
    const { legalOf, release } = slowSecondReading();
    const accept = vi.fn(() => Promise.resolve({ workspaceId: 'w1' }));
    render(InvitePage, {
      props: {
        token: 'the-token',
        signedInAs: undefined,
        preview: () =>
          Promise.resolve({ workspaceName: 'Acme', inviterName: 'Ada', ssoRequired: false }),
        accept,
        onSignIn: vi.fn(() => Promise.resolve()),
        onJoined: vi.fn(),
        onSessionEnded: vi.fn(),
        onSso: vi.fn(() => Promise.resolve()),
        homeHref: '/',
        legalOf,
      },
    });
    await screen.findByTestId('invite-summary');
    await fill(/email/i, 'grace@example.test');
    await fill(/^password$/i, 'a long password');
    await fill(/^confirm password$/i, 'a long password');
    await fireEvent.click(await screen.findByRole('checkbox', { name: AGREE }));
    await fireEvent.click(screen.getByRole('button', { name: 'Create account and join' }));
    await changedMeanwhile(legalOf, release);
    expect(accept).not.toHaveBeenCalled();
  });
});
