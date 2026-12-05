/**
 * The window's title (`layout/window-title.svelte.ts`): what is shown before
 * what holds it, the app's name after, stacked child screens overriding outer
 * screens until unmounted, and route screens updating `document.title` without
 * exposing tokens or credentials.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import MyTimePage from '../../../src/app/MyTimePage.svelte';
import NotFound from '../../../src/app/NotFound.svelte';
import type { Router } from '../../../src/app/router.svelte.ts';
import InvitePage from '$lib/features/account/InvitePage.svelte';
import SignInPage from '$lib/features/account/SignInPage.svelte';
import OrgPage from '$lib/features/organization/OrgPage.svelte';
import { m } from '$lib/i18n/paraglide/messages.js';
import { windowTitle } from '$lib/layout/window-title.svelte.ts';
import { BackendError } from '$lib/state/backend.ts';
import { OrgAdmin } from '$lib/state/org-admin.svelte.ts';
import type { Organizations } from '$lib/state/organization.ts';

import { setup } from '../../state/support.ts';
import { mountTitleHost } from './window-title-host.svelte.ts';

afterEach(() => {
  cleanup();
  document.title = 'fvoci';
});

describe('the window title', () => {
  it('names the item, then what holds it, then the app', () => {
    expect(windowTitle(['Book the venue', 'Launch plan'])).toBe(
      'Book the venue · Launch plan — fvoci',
    );
    expect(windowTitle(['Getting started', 'Handbook'])).toBe('Getting started · Handbook — fvoci');
    expect(windowTitle(['일기', '11월 26일'])).toBe('일기 · 11월 26일 — fvoci');
  });

  it('leaves out what is not there, and is the app alone for nothing', () => {
    expect(windowTitle([undefined, 'Launch plan'])).toBe('Launch plan — fvoci');
    expect(windowTitle([undefined, 'Handbook'])).toBe('Handbook — fvoci');
    expect(windowTitle([' ', undefined])).toBe('fvoci');
  });

  it('updates document.title reactively, lets inner screens override outer ones, and restores on unmount', async () => {
    const outer = mountTitleHost([undefined, 'Launch plan']);
    await tick();
    expect(document.title).toBe('Launch plan — fvoci');

    outer.parts = ['Ship a11y', 'Launch plan'];
    await tick();
    expect(document.title).toBe('Ship a11y · Launch plan — fvoci');

    const inner = mountTitleHost(['Page not found']);
    await tick();
    expect(document.title).toBe('Page not found — fvoci');

    inner.destroy();
    await tick();
    expect(document.title).toBe('Ship a11y · Launch plan — fvoci');

    outer.destroy();
    await tick();
    expect(document.title).toBe('fvoci');
  });

  it('lets a child screen win when parent and child mount in the same flush, and restores the parent when the child unmounts', async () => {
    const { workspace } = setup();
    const router = {
      href: () => '/',
      go: vi.fn(),
    } as unknown as Router;

    try {
      // Before `workspace.load()`, `workspace.me` is undefined so `MyTimePage` mounts `<NotFound>` in the same flush.
      const view = render(MyTimePage, { props: { workspace, router } });
      await tick();
      expect(document.title).toBe('Page not found — fvoci');

      // Loading the workspace unmounts `<NotFound>` and reveals `MyTimeScreen`, restoring `MyTimePage`'s title.
      await workspace.load();
      await waitFor(() => {
        expect(document.title).toBe(`${m.time_title()} — fvoci`);
      });

      view.unmount();
      expect(document.title).toBe('fvoci');
    } finally {
      workspace.close();
    }
  });

  it('names NotFound, SignInPage, InvitePage, and OrgPage without leaking tokens', async () => {
    const router = {
      href: () => '/',
      go: vi.fn(),
    } as unknown as Router;

    const notFound = render(NotFound, { props: { router } });
    await tick();
    expect(document.title).toBe('Page not found — fvoci');
    notFound.unmount();
    expect(document.title).toBe('fvoci');

    const signIn = render(SignInPage, {
      props: {
        onSignIn: () => Promise.resolve(),
        onRegister: () => Promise.resolve('waiting'),
        optionsOf: () => Promise.resolve({ registrationOpen: true, emailVerification: false }),
      },
    });
    await tick();
    expect(document.title).toBe('Sign in — fvoci');
    await fireEvent.click(await screen.findByRole('button', { name: /Create an account/ }));
    await tick();
    expect(document.title).toBe('Create an account — fvoci');
    signIn.unmount();
    expect(document.title).toBe('fvoci');

    const secretToken = 'secret-invite-token-999';
    const invite = render(InvitePage, {
      props: {
        token: secretToken,
        signedInAs: undefined,
        preview: () =>
          Promise.resolve({
            inviterName: 'Ada',
            workspaceName: 'Confidential Org',
            containerTitle: 'Confidential Project',
            containerKind: 'board',
            ssoRequired: false,
          }),
        accept: () => Promise.resolve('waiting'),
        onSignIn: () => Promise.resolve(),
        onJoined: vi.fn(),
        onSessionEnded: vi.fn(),
        onSso: () => Promise.resolve(),
        homeHref: '/',
      },
    });
    await waitFor(() => {
      expect(document.title).toBe('Invitation — fvoci');
    });
    expect(document.title).not.toContain(secretToken);
    expect(document.title).not.toContain('Confidential Project');
    invite.unmount();
    expect(document.title).toBe('fvoci');

    const unavailableInvite = render(InvitePage, {
      props: {
        token: secretToken,
        signedInAs: undefined,
        preview: () => Promise.reject(new BackendError(404, { reason: 'invitation_unavailable' })),
        accept: () => Promise.resolve('waiting'),
        onSignIn: () => Promise.resolve(),
        onJoined: vi.fn(),
        onSessionEnded: vi.fn(),
        onSso: () => Promise.resolve(),
        homeHref: '/',
      },
    });
    await waitFor(() => {
      expect(document.title).toBe(`${m.invite_unavailable_title()} — fvoci`);
    });
    unavailableInvite.unmount();
    expect(document.title).toBe('fvoci');

    const orgApi = {
      organization: () =>
        Promise.resolve({ id: 'o1', name: 'Acme', publicLinks: true, defaultWorkspaceId: 'w1' }),
      workspaces: () => Promise.resolve([]),
      members: () =>
        Promise.resolve([{ userId: 'u1', username: 'ada', displayName: 'Ada', role: 'admin' }]),
      records: () => Promise.resolve([]),
      oidcProvider: () => Promise.resolve(undefined),
    } as unknown as Organizations;
    const admin = new OrgAdmin(orgApi, 'o1');
    await admin.load();
    const org = render(OrgPage, {
      props: {
        admin,
        locale: 'en-US',
        meId: 'u1',
        homeHref: '/',
        workspaceHref: (id: string) => `/w/${id}`,
        onSsoSignIn: () => Promise.resolve(),
      },
    });
    await tick();
    expect(document.title).toBe('Acme · Organization — fvoci');
    org.unmount();
    expect(document.title).toBe('fvoci');
  });

  it('ignores out-of-order InvitePage preview completions when token changes', async () => {
    let rejectA: ((reason: unknown) => void) | undefined;
    let resolveC: ((found: unknown) => void) | undefined;

    const preview = vi.fn((tok: string) => {
      if (tok === 'tok-a') {
        return new Promise<never>((_resolve, reject) => {
          rejectA = reject;
        });
      }
      if (tok === 'tok-b') {
        return Promise.resolve({
          inviterName: 'Ada',
          workspaceName: 'Acme',
          ssoRequired: false,
        });
      }
      if (tok === 'tok-c') {
        return new Promise((resolve) => {
          resolveC = resolve;
        });
      }
      return Promise.reject(new BackendError(404, { reason: 'invitation_unavailable' }));
    });

    const view = render(InvitePage, {
      props: {
        token: 'tok-a',
        signedInAs: undefined,
        preview: preview as never,
        accept: () => Promise.resolve('waiting'),
        onSignIn: () => Promise.resolve(),
        onJoined: vi.fn(),
        onSessionEnded: vi.fn(),
        onSso: () => Promise.resolve(),
        homeHref: '/',
      },
    });

    // Navigate from slow unavailable `tok-a` to valid `tok-b`.
    await view.rerender({
      token: 'tok-b',
      signedInAs: undefined,
      preview: preview as never,
      accept: () => Promise.resolve('waiting'),
      onSignIn: () => Promise.resolve(),
      onJoined: vi.fn(),
      onSessionEnded: vi.fn(),
      onSso: () => Promise.resolve(),
      homeHref: '/',
    });
    await waitFor(() => {
      expect(document.title).toBe(`${m.invite_page_title()} — fvoci`);
    });

    // Stale `tok-a` fails with `invitation_unavailable` AFTER `tok-b` succeeded — title stays `Invitation`.
    rejectA?.(new BackendError(404, { reason: 'invitation_unavailable' }));
    await Promise.resolve();
    await tick();
    expect(document.title).toBe(`${m.invite_page_title()} — fvoci`);

    // Reverse race: slow valid `tok-c` followed by fast unavailable `tok-d`.
    await view.rerender({
      token: 'tok-c',
      signedInAs: undefined,
      preview: preview as never,
      accept: () => Promise.resolve('waiting'),
      onSignIn: () => Promise.resolve(),
      onJoined: vi.fn(),
      onSessionEnded: vi.fn(),
      onSso: () => Promise.resolve(),
      homeHref: '/',
    });
    await view.rerender({
      token: 'tok-d',
      signedInAs: undefined,
      preview: preview as never,
      accept: () => Promise.resolve('waiting'),
      onSignIn: () => Promise.resolve(),
      onJoined: vi.fn(),
      onSessionEnded: vi.fn(),
      onSso: () => Promise.resolve(),
      homeHref: '/',
    });
    await waitFor(() => {
      expect(document.title).toBe(`${m.invite_unavailable_title()} — fvoci`);
    });

    // Stale `tok-c` resolves AFTER `tok-d` failed — title stays unavailable.
    resolveC?.({ inviterName: 'Ada', workspaceName: 'Acme', ssoRequired: false });
    await Promise.resolve();
    await tick();
    expect(document.title).toBe(`${m.invite_unavailable_title()} — fvoci`);

    view.unmount();
  });
});
