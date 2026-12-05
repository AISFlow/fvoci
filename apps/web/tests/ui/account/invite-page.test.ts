/**
 * The page of an invitation: what it says of the link, and how whoever reads
 * it gets in (signed in: a press; signed out: an account to make, or the one
 * they have). And the sign-in page of a server that takes nobody without one.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { m } from '$lib/i18n/paraglide/messages.js';
import { setLocale } from '$lib/i18n/paraglide/runtime.js';

import InvitePage from '$lib/features/account/InvitePage.svelte';
import SignInPage from '$lib/features/account/SignInPage.svelte';
import {
  BackendError,
  type AcceptedInvitation,
  type InvitationPreview,
  type LoginOptions,
  type NewAccount,
} from '$lib/state/backend.ts';

afterEach(cleanup);

const GONE = new BackendError(404, { detail: 'no', reason: 'invitation_unavailable' });
const SSO_REQUIRED = new BackendError(401, { reason: 'sso_required', orgId: 'org-a' });

/** What a link says of where it leads, for an organization that takes any session. */
const OPEN: InvitationPreview = { workspaceName: 'Acme', inviterName: 'Ada', ssoRequired: false };

function mount(options: {
  preview?: () => Promise<InvitationPreview>;
  accept?: (token: string, account?: NewAccount) => Promise<AcceptedInvitation>;
  signedInAs?: string;
  onSignIn?: (email: string, password: string) => Promise<void>;
  onSso?: (orgId: string) => Promise<void>;
  optionsOf?: (orgId: string | undefined) => Promise<LoginOptions>;
  forgotHref?: string;
}) {
  const accept = vi.fn(options.accept ?? (() => Promise.resolve({ workspaceId: 'w1' })));
  const onSignIn = vi.fn(options.onSignIn ?? (() => Promise.resolve()));
  const onJoined = vi.fn();
  const onSessionEnded = vi.fn();
  const onSso = vi.fn(options.onSso ?? (() => Promise.resolve()));
  render(InvitePage, {
    props: {
      token: 'the-token',
      signedInAs: options.signedInAs,
      preview: options.preview ?? (() => Promise.resolve(OPEN)),
      accept,
      onSignIn,
      onJoined,
      onSessionEnded,
      onSso,
      homeHref: '/',
      ...(options.optionsOf ? { optionsOf: options.optionsOf } : {}),
      ...(options.forgotHref ? { forgotHref: options.forgotHref } : {}),
    },
  });
  return { accept, onSignIn, onJoined, onSessionEnded, onSso };
}

async function fill(label: RegExp | string, value: string): Promise<void> {
  await fireEvent.input(screen.getByLabelText(label), { target: { value } });
}

async function fillNewPassword(value: string): Promise<void> {
  await fill(/^password$/i, value);
  await fill(/^confirm password$/i, value);
}

describe('the page of an invitation', () => {
  it('says who invites and where to, and lets in whoever is signed in with one press', async () => {
    const { accept, onSignIn, onJoined } = mount({ signedInAs: 'Grace (@grace)' });
    expect(await screen.findByTestId('invite-summary')).toHaveTextContent(
      'Ada invited you to Acme',
    );
    expect(screen.getByText('You are signed in as Grace (@grace).')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Join' }));
    await waitFor(() => {
      expect(onJoined).toHaveBeenCalledExactlyOnceWith({ workspaceId: 'w1' });
    });
    expect(accept).toHaveBeenCalledExactlyOnceWith('the-token');
    expect(onSignIn).not.toHaveBeenCalled();
  });

  it('names the board a guest is invited to', async () => {
    mount({
      preview: () => Promise.resolve({ ...OPEN, containerTitle: 'Roadmap' }),
    });
    expect(await screen.findByTestId('invite-summary')).toHaveTextContent(
      'Ada invited you to the board “Roadmap” of Acme',
    );
  });

  it('names the organization, never a workspace, when the workspace has no name, in both languages', async () => {
    const cases = [
      { locale: 'en', board: undefined, want: 'Ada invited you to their organization' },
      {
        locale: 'en',
        board: 'Roadmap',
        want: 'Ada invited you to the board “Roadmap” of their organization',
      },
      { locale: 'ko', board: undefined, want: 'Ada 님이 조직에 초대했습니다' },
      { locale: 'ko', board: 'Roadmap', want: 'Ada 님이 조직의 보드 “Roadmap”에 초대했습니다' },
    ] as const;
    try {
      for (const { locale, board, want } of cases) {
        void setLocale(locale, { reload: false });
        mount({
          preview: () =>
            Promise.resolve({
              ...OPEN,
              workspaceName: '',
              ...(board === undefined ? {} : { containerTitle: board }),
            }),
        });
        const summary = await screen.findByTestId('invite-summary');
        expect(summary.textContent.trim()).toBe(want);
        expect(screen.getByTestId('invite-page').textContent).not.toMatch(
          /workspace|워크스페이스/i,
        );
        cleanup();
      }
    } finally {
      void setLocale('en', { reload: false });
    }
  });

  it('makes an account for whoever has none, lets it in, and signs it in', async () => {
    const order: string[] = [];
    const { accept, onSignIn, onJoined } = mount({
      accept: () => {
        order.push('accept');
        return Promise.resolve({ workspaceId: 'w1', containerId: 'b1' });
      },
      onSignIn: () => {
        order.push('signIn');
        return Promise.resolve();
      },
    });
    await screen.findByTestId('invite-register-form');
    await fill(/^name \(optional\)$/i, 'Grace Hopper');
    await fill(/email/i, ' grace@example.test ');
    await fillNewPassword('a long password');
    await fireEvent.click(screen.getByRole('button', { name: 'Create account and join' }));
    await waitFor(() => {
      expect(onJoined).toHaveBeenCalledExactlyOnceWith({ workspaceId: 'w1', containerId: 'b1' });
    });
    // No handle: the server makes one of the address.
    expect(accept).toHaveBeenCalledExactlyOnceWith('the-token', {
      displayName: 'Grace Hopper',
      email: 'grace@example.test',
      password: 'a long password',
    });
    expect(onSignIn).toHaveBeenCalledExactlyOnceWith('grace@example.test', 'a long password');
    expect(order).toEqual(['accept', 'signIn']);
  });

  it('says what is wrong with an account beside its fields', async () => {
    const { onJoined } = mount({
      accept: () =>
        Promise.reject(
          new BackendError(409, {
            detail: 'taken',
            reason: 'email_taken',
            errors: [{ pointer: '/account/email', detail: 'taken', reason: 'email_taken' }],
          }),
        ),
    });
    await screen.findByTestId('invite-register-form');
    await fill(/email/i, 'grace@example.test');
    await fillNewPassword('a long password');
    await fireEvent.click(screen.getByRole('button', { name: 'Create account and join' }));
    expect(await screen.findByTestId('problem-email')).toHaveTextContent(
      'An account with that email address exists already.',
    );
    expect(screen.getAllByRole('alert')).toHaveLength(1);
    expect(onJoined).not.toHaveBeenCalled();
  });

  it('signs in whoever has an account, and lets that in', async () => {
    const { accept, onSignIn, onJoined } = mount({});
    await screen.findByTestId('invite-register-form');
    await fireEvent.click(screen.getByRole('button', { name: 'Have an account? Sign in' }));
    await fill(/^email address$/i, ' grace@example.test ');
    await fill(/^password$/i, 'a long password');
    await fireEvent.click(screen.getByRole('button', { name: 'Sign in and join' }));
    await waitFor(() => {
      expect(onJoined).toHaveBeenCalledExactlyOnceWith({ workspaceId: 'w1' });
    });
    expect(onSignIn).toHaveBeenCalledExactlyOnceWith('grace@example.test', 'a long password');
    expect(accept).toHaveBeenCalledExactlyOnceWith('the-token');
  });

  it('says of a link that lets nobody in only that, with no form', async () => {
    mount({ preview: () => Promise.reject(GONE) });
    expect(await screen.findByTestId('invite-unavailable')).toHaveTextContent(
      'This invite link cannot be used',
    );
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Go to the first page' })).toHaveAttribute('href', '/');
  });

  it('says so too when the link stops letting anybody in while the page is open', async () => {
    const { onJoined } = mount({ signedInAs: 'grace', accept: () => Promise.reject(GONE) });
    await fireEvent.click(await screen.findByRole('button', { name: 'Join' }));
    expect(await screen.findByTestId('invite-unavailable')).toBeInTheDocument();
    expect(onJoined).not.toHaveBeenCalled();
  });

  it('starts again, signed out, when the session ended before the press', async () => {
    const { onJoined, onSessionEnded } = mount({
      signedInAs: 'grace',
      accept: () => Promise.reject(new BackendError(401, { detail: 'no session' })),
    });
    await fireEvent.click(await screen.findByRole('button', { name: 'Join' }));
    await waitFor(() => {
      expect(onSessionEnded).toHaveBeenCalledOnce();
    });
    expect(onJoined).not.toHaveBeenCalled();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('sends whoever is signed in another way through the single sign-on of an organization that takes no password', async () => {
    const { onJoined, onSessionEnded, onSso } = mount({
      signedInAs: 'grace',
      accept: () => Promise.reject(SSO_REQUIRED),
    });
    await fireEvent.click(await screen.findByRole('button', { name: 'Join' }));
    expect(await screen.findByTestId('invite-sso')).toHaveTextContent(
      'opens only for its own single sign-on, and you are signed in another way',
    );
    expect(onSessionEnded).not.toHaveBeenCalled();
    expect(onJoined).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Continue with single sign-on' }));
    expect(onSso).toHaveBeenCalledExactlyOnceWith('org-a');
  });

  it('tells a good password apart from the single sign-on an organization asks for', async () => {
    const { onSignIn, onSso } = mount({ accept: () => Promise.reject(SSO_REQUIRED) });
    await fireEvent.click(await screen.findByRole('button', { name: 'Have an account? Sign in' }));
    await fill(/^Email address$/, 'grace@example.test');
    await fill(/^Password/, 'the password');
    await fireEvent.click(screen.getByRole('button', { name: 'Sign in and join' }));
    expect(await screen.findByTestId('invite-sso')).toBeInTheDocument();
    expect(onSignIn).toHaveBeenCalledExactlyOnceWith('grace@example.test', 'the password');
    expect(screen.queryByText(/name or password/i)).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Continue with single sign-on' }));
    expect(onSso).toHaveBeenCalledExactlyOnceWith('org-a');
  });

  it('leads to the provider before any form when the link says its organization takes no password', async () => {
    const { onSso, onSignIn, accept } = mount({
      preview: () => Promise.resolve({ ...OPEN, ssoRequired: true, organizationId: 'org-a' }),
    });
    expect(await screen.findByTestId('invite-sso')).toHaveTextContent('Ada invited you to Acme');
    expect(screen.queryByTestId('invite-register-form')).not.toBeInTheDocument();
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
    // Nobody is signed in another way yet: only what the organization takes is said.
    const said = screen.getByTestId('invite-sso').textContent;
    expect(said).toContain(
      'opens only for its own single sign-on. Continue with single sign-on to join.',
    );
    expect(said).not.toContain('signed in another way');
    expect(accept).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByTestId('invite-sso-continue'));
    expect(onSso).toHaveBeenCalledExactlyOnceWith('org-a');
    expect(onSignIn).not.toHaveBeenCalled();
  });

  it('says the same in Korean, with no word of a sign-in that is another', async () => {
    try {
      void setLocale('ko', { reload: false });
      mount({
        preview: () => Promise.resolve({ ...OPEN, ssoRequired: true, organizationId: 'org-a' }),
      });
      const said = (await screen.findByTestId('invite-sso')).textContent;
      expect(said).toContain('SSO로 로그인해야만 들어올 수 있습니다');
      expect(said).not.toContain('다른 방법으로 로그인');
    } finally {
      void setLocale('en', { reload: false });
    }
  });

  it('keeps the press to join for who is signed in, which the server refuses for the provider when it must', async () => {
    const { accept } = mount({
      signedInAs: 'grace',
      preview: () => Promise.resolve({ ...OPEN, ssoRequired: true, organizationId: 'org-a' }),
      accept: () => Promise.reject(SSO_REQUIRED),
    });
    expect(await screen.findByTestId('invite-join')).toBeInTheDocument();
    expect(screen.queryByTestId('invite-sso')).not.toBeInTheDocument();
    await fireEvent.click(screen.getByTestId('invite-join'));
    expect(await screen.findByTestId('invite-sso')).toBeInTheDocument();
    expect(accept).toHaveBeenCalledOnce();
  });

  it('shows the form as before for a link of an organization that takes passwords', async () => {
    mount({ preview: () => Promise.resolve({ ...OPEN, ssoRequired: false }) });
    expect(await screen.findByTestId('invite-register-form')).toBeInTheDocument();
    expect(screen.queryByTestId('invite-sso')).not.toBeInTheDocument();
  });

  it('leads a forgotten password of an account that exists to its page, where the server mails', async () => {
    const optionsOf = vi.fn(() => Promise.resolve({ registrationOpen: true, mailEnabled: true }));
    mount({ optionsOf, forgotHref: '/base/forgot-password' });
    await screen.findByTestId('invite-register-form');
    expect(screen.queryByTestId('invite-forgot')).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Have an account? Sign in' }));
    const link = await screen.findByRole('link', { name: m.reset_forgot() });
    expect(link).toHaveAttribute('href', '/base/forgot-password');
    expect(link).toHaveAttribute('data-testid', 'invite-forgot');
    expect(optionsOf).toHaveBeenCalledWith(undefined);
    await fireEvent.click(screen.getByRole('button', { name: 'No account yet? Create one' }));
    expect(screen.queryByTestId('invite-forgot')).not.toBeInTheDocument();
  });

  it('offers no link to reset a password where the server sends no mail, or cannot say', async () => {
    const cases: ((orgId: string | undefined) => Promise<LoginOptions>)[] = [
      () => Promise.resolve({ registrationOpen: true, mailEnabled: false }),
      () => Promise.resolve({ registrationOpen: true }),
      () => Promise.reject(new Error('offline')),
    ];
    for (const optionsOf of cases) {
      mount({ optionsOf, forgotHref: '/forgot-password' });
      await fireEvent.click(
        await screen.findByRole('button', { name: 'Have an account? Sign in' }),
      );
      await screen.findByTestId('invite-sign-in-form');
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(screen.queryByTestId('invite-forgot')).not.toBeInTheDocument();
      cleanup();
    }
  });

  it('offers no such link without the address of its page', async () => {
    mount({ optionsOf: () => Promise.resolve({ registrationOpen: true, mailEnabled: true }) });
    await fireEvent.click(await screen.findByRole('button', { name: 'Have an account? Sign in' }));
    await screen.findByTestId('invite-sign-in-form');
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(screen.queryByTestId('invite-forgot')).not.toBeInTheDocument();
  });

  it('offers to try again when the link could not be read at all', async () => {
    mount({ preview: () => Promise.reject(new Error('offline')) });
    expect(await screen.findByRole('button', { name: 'Try again' })).toBeInTheDocument();
    expect(screen.queryByTestId('invite-unavailable')).not.toBeInTheDocument();
  });

  it('passes the captured acceptedToken into accept and ignores stale unavailable errors if token changes mid-acceptance', async () => {
    let resolveSignIn: (() => void) | undefined;
    let rejectAcceptA: ((reason: unknown) => void) | undefined;
    const accept = vi.fn((tok: string) => {
      if (tok === 'tok-a') {
        return new Promise<AcceptedInvitation>((_resolve, reject) => {
          rejectAcceptA = reject;
        });
      }
      return Promise.resolve({ workspaceId: 'w2' });
    });
    const onSignIn = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          resolveSignIn = resolve;
        }),
    );
    const props = {
      signedInAs: undefined,
      preview: () => Promise.resolve(OPEN),
      accept,
      onSignIn,
      onJoined: vi.fn(),
      onSessionEnded: vi.fn(),
      onSso: vi.fn(() => Promise.resolve()),
      homeHref: '/',
    };

    const view = render(InvitePage, { props: { ...props, token: 'tok-a' } });
    await screen.findByTestId('invite-register-form');
    await fireEvent.click(screen.getByRole('button', { name: 'Have an account? Sign in' }));
    await fill(/^email address$/i, 'grace@example.test');
    await fill(/^password$/i, 'a long password');
    await fireEvent.click(screen.getByRole('button', { name: 'Sign in and join' }));
    await waitFor(() => {
      expect(resolveSignIn).toBeDefined();
    });

    // Token prop changes to 'tok-b' while `onSignIn` is still in flight.
    await view.rerender({ ...props, token: 'tok-b' });
    resolveSignIn?.();
    await waitFor(() => {
      expect(accept).toHaveBeenCalledExactlyOnceWith('tok-a');
    });

    // Stale `accept('tok-a')` fails with `invitation_unavailable` — must NOT mark 'tok-b' unavailable.
    rejectAcceptA?.(GONE);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(screen.queryByTestId('invite-unavailable')).not.toBeInTheDocument();
    expect(await screen.findByTestId('invite-summary')).toBeInTheDocument();
  });
});

describe('the sign-in page and who may make an account', () => {
  function signInPage(registrationOpen: boolean) {
    const onRegister = vi.fn(() => Promise.resolve('made' as const));
    const onSignIn = vi.fn(() => Promise.resolve());
    render(SignInPage, {
      props: { onSignIn, onRegister, optionsOf: () => Promise.resolve({ registrationOpen }) },
    });
    return { onRegister, onSignIn };
  }

  it('makes an account on its own by default, which names no organization', async () => {
    const { onRegister, onSignIn } = signInPage(true);
    await fireEvent.click(
      await screen.findByRole('button', { name: 'New here? Create an account' }),
    );
    expect(await screen.findByTestId('register-solo')).toBeChecked();
    expect(screen.queryByLabelText(m.account_organization_name())).toBeNull();
    await fill(/email/i, 'ada@example.test');
    await fillNewPassword('a long password');
    await fireEvent.click(screen.getByRole('button', { name: 'Create account' }));
    await waitFor(() => {
      expect(onSignIn).toHaveBeenCalledExactlyOnceWith('ada@example.test', 'a long password');
    });
    expect(onRegister).toHaveBeenCalledExactlyOnceWith({
      displayName: '',
      email: 'ada@example.test',
      password: 'a long password',
    });
  });

  it('asks for the name of what is started when the reader works together with others', async () => {
    const { onRegister } = signInPage(true);
    await fireEvent.click(
      await screen.findByRole('button', { name: 'New here? Create an account' }),
    );
    await fireEvent.click(await screen.findByTestId('register-together'));
    await fill(m.account_organization_name(), ' Acme ');
    await fill(/email/i, 'ada@example.test');
    await fillNewPassword('a long password');
    await fireEvent.click(screen.getByRole('button', { name: 'Create account' }));
    await waitFor(() => {
      expect(onRegister).toHaveBeenCalledExactlyOnceWith({
        organizationName: 'Acme',
        displayName: '',
        email: 'ada@example.test',
        password: 'a long password',
      });
    });
  });

  it('sends nothing with a blank name where one was asked for, and says so at the field', async () => {
    const { onRegister } = signInPage(true);
    await fireEvent.click(
      await screen.findByRole('button', { name: 'New here? Create an account' }),
    );
    await fireEvent.click(await screen.findByTestId('register-together'));
    await fill(m.account_organization_name(), '   ');
    await fill(/email/i, 'ada@example.test');
    await fill(/^password$/i, 'a long password');
    await fireEvent.submit(screen.getByTestId('register-form'));
    expect(await screen.findByTestId('problem-organizationName')).toHaveTextContent(
      'Fill this in.',
    );
    await waitFor(() => {
      expect(screen.getByLabelText(m.account_organization_name())).toHaveFocus();
    });
    expect(onRegister).not.toHaveBeenCalled();
  });

  it('asks the first account of the server for the name, with no choice, and says why', async () => {
    const onRegister = vi.fn(() => Promise.resolve('made' as const));
    render(SignInPage, {
      props: {
        onSignIn: vi.fn(() => Promise.resolve()),
        onRegister,
        optionsOf: () => Promise.resolve({ registrationOpen: true, organizationRequired: true }),
      },
    });
    await fireEvent.click(
      await screen.findByRole('button', { name: 'New here? Create an account' }),
    );
    expect(await screen.findByTestId('register-first')).toHaveTextContent(
      'The first account of this server creates its',
    );
    expect(screen.queryByTestId('register-use')).toBeNull();
    await fill(m.account_organization_name(), 'Acme');
    await fill(/email/i, 'ada@example.test');
    await fillNewPassword('a long password');
    await fireEvent.click(screen.getByRole('button', { name: 'Create account' }));
    await waitFor(() => {
      expect(onRegister).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({ organizationName: 'Acme', email: 'ada@example.test' }),
      );
    });
  });

  it('leaves a blank name of the first account to the server, which tells it with all else wrong', async () => {
    const onRegister = vi.fn(() => Promise.resolve('made' as const));
    render(SignInPage, {
      props: {
        onSignIn: vi.fn(() => Promise.resolve()),
        onRegister,
        optionsOf: () => Promise.resolve({ registrationOpen: true, organizationRequired: true }),
      },
    });
    await fireEvent.click(
      await screen.findByRole('button', { name: 'New here? Create an account' }),
    );
    await screen.findByTestId('register-first');
    await fill(/email/i, 'ada@example.test');
    await fillNewPassword('a long password');
    await fireEvent.submit(screen.getByTestId('register-form'));
    await waitFor(() => {
      expect(onRegister).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({ organizationName: '', email: 'ada@example.test' }),
      );
    });
  });

  it('blocks mismatched password confirmation, focuses confirm field, toggles visibility, and updates PIPA checklist', async () => {
    try {
      void setLocale('ko', { reload: false });
      const { onRegister } = signInPage(true);

      // Sign-in mode has show/hide toggle and no confirm field.
      expect(screen.queryByLabelText('비밀번호 확인')).toBeNull();
      const loginPw = screen.getByLabelText('비밀번호');
      const loginToggle = screen.getByRole('button', { name: '비밀번호 보기' });
      expect(loginPw).toHaveAttribute('type', 'password');
      expect(loginToggle).toHaveAttribute('aria-pressed', 'false');
      await fireEvent.click(loginToggle);
      expect(loginPw).toHaveAttribute('type', 'text');
      expect(loginToggle).toHaveAttribute('aria-label', '비밀번호 보기');
      expect(loginToggle).toHaveAttribute('aria-pressed', 'true');
      expect(loginToggle).toHaveAttribute('title', '비밀번호 숨기기');

      // Switch to register mode.
      await fireEvent.click(await screen.findByRole('button', { name: '처음인가요? 계정 만들기' }));
      await fill('이메일 주소', 'ada_1234@example.test');
      const pw = screen.getByLabelText('비밀번호');
      const confirm = screen.getByLabelText('비밀번호 확인');

      expect(screen.getByTestId('password-rule-classes')).toHaveTextContent('•');
      expect(screen.getByTestId('password-rule-distinct')).toHaveTextContent('•');

      await fireEvent.input(pw, { target: { value: 'ada_1234' } });
      expect(screen.getByTestId('password-rule-distinct')).toHaveTextContent('•');

      await fireEvent.input(pw, { target: { value: 'Pa$$word1' } });
      expect(screen.getByTestId('password-rule-classes')).toHaveTextContent('✓');
      expect(screen.getByTestId('password-rule-distinct')).toHaveTextContent('✓');
      await fireEvent.input(confirm, { target: { value: 'Pa$$word2' } });
      expect(screen.getByTestId('problem-password-confirm')).toHaveTextContent(
        '비밀번호가 일치하지 않습니다.',
      );
      await fireEvent.submit(screen.getByTestId('register-form'));
      await waitFor(() => {
        expect(confirm).toHaveFocus();
      });
      expect(onRegister).not.toHaveBeenCalled();

      await fireEvent.input(confirm, { target: { value: 'Pa$$word1' } });
      expect(screen.queryByTestId('problem-password-confirm')).toBeNull();
      expect(screen.getByTestId('password-confirm-match')).toHaveTextContent(
        '비밀번호가 일치합니다.',
      );
      await fireEvent.submit(screen.getByTestId('register-form'));
      await waitFor(() => {
        expect(onRegister).toHaveBeenCalledOnce();
      });
    } finally {
      void setLocale('en', { reload: false });
    }
  });

  it('offers no account where the server has its organization, and says what to ask for', async () => {
    signInPage(false);
    expect(await screen.findByTestId('invitation-needed')).toHaveTextContent(
      'No account yet? Ask an administrator of your organization for an invite link.',
    );
    expect(screen.queryByRole('button', { name: /create an account/i })).not.toBeInTheDocument();
  });
});
