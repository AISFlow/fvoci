<!--
  The page of an invitation: what the link of an invitation opens
  (`/invite/<token>`).

  It says who invites and where to, and lets in whoever reads it: somebody
  signed in joins with a press; somebody who is not makes an account, or
  signs in with the one they have, and joins with that. A link that lets
  nobody in is said to be so in one way, whatever is wrong with it: the
  server tells no more.

  An account signs in at its email address, and is made without a handle,
  which the server makes of the address. Making an account does not sign in
  on the server, so the page signs in right after with what was typed. A
  refusal is told as `problems.ts` says.
  An organization that takes no password lets in no session but one of its
  single sign-on: the page says so and offers the way through it, which comes back
  to this page. For somebody signed out the link says it before any form is shown
  (`ssoRequired` of the preview); for somebody signed in a password session, the
  refusal of the join does.

  Where the server mails, the form to sign in with an account that exists leads to
  the page that resets a forgotten password, as the sign-in page does.

  Where the server names the pages of its terms, they are linked at the foot of
  the page, and a new account is made only with the box checked that says its
  person is 14 or older and agrees to them (`TermsConsent.svelte`).
-->
<script lang="ts">
  import { tick } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { nameWindow } from '$lib/layout/window-title.svelte.ts';
  import {
    isBackendError,
    isSignedOut,
    ssoOrgOf,
    type AcceptedInvitation,
    type InvitationPreview,
    type LoginOptions,
    type NewAccount,
  } from '$lib/state/backend.ts';
  import { Button } from '$lib/ui/button/index.js';
  import SubmitButton from '$lib/components/submit-button/SubmitButton.svelte';
  import type { WaitingAccount } from '$lib/state/email-verification.ts';
  import { forgetInviteToken } from '$lib/fragment-token.ts';
  import type { LegalLinks as Links } from '$lib/logic/legal-links.ts';
  import type { PasswordConfirmHandle } from '$lib/logic/password-policy.ts';
  import { withRecoveryEmail } from '$lib/logic/recovery-links.ts';
  import AccountFields from './AccountFields.svelte';
  import CheckMailPage from './CheckMailPage.svelte';
  import InviteSignInFields from './InviteSignInFields.svelte';
  import LegalLinks from './LegalLinks.svelte';
  import ResendLink from './ResendLink.svelte';
  import TermsConsent from './TermsConsent.svelte';
  import { TermsAgreement } from './terms-agreement.svelte.ts';
  import {
    accountFieldsUnder,
    formProblemsOf,
    type AccountField,
    type FieldProblems,
  } from './problems.ts';

  interface Props {
    /** The token of the link, from the address. */
    token: string;
    /** The name of whoever is signed in; undefined for nobody. */
    signedInAs: string | undefined;
    preview: (token: string) => Promise<InvitationPreview>;
    /** Lets in, or makes a new account wait for its address to be confirmed (`waiting`). */
    accept: (token: string, account?: NewAccount) => Promise<AcceptedInvitation | 'waiting'>;
    /** Mails a new account that waits for its address a new link. */
    onResend?: (waiting: WaitingAccount) => Promise<void>;
    /** Signs in at the email address. */
    onSignIn: (email: string, password: string) => Promise<void>;
    /** Shows where the invitation let the reader in. */
    onJoined: (accepted: AcceptedInvitation) => void;
    /**
     * Whoever was signed in no longer is (the session ended while the page was
     * open): the page is to be shown again, to nobody.
     */
    onSessionEnded: () => void;
    /** Starts a sign-in through the organization's single sign-on, to come back here. */
    onSso: (orgId: string) => Promise<void>;
    /** The address of the app's first page, for a link that lets nobody in. */
    homeHref: string;
    /** The pages of the server's terms (`Account.legalLinks`); none without it. */
    legalOf?: () => Promise<Links>;
    /** What the server says of itself (`Account.loginOptions`): whether it mails decides the forgotten-password link. */
    optionsOf?: (orgId: string | undefined) => Promise<LoginOptions>;
    /** Where "Forgot your password?" leads; the link shows only while the server sends mail. */
    forgotHref?: string;
  }

  let {
    token,
    signedInAs,
    preview,
    accept,
    onResend,
    onSignIn,
    onJoined,
    onSessionEnded,
    onSso,
    homeHref,
    legalOf,
    optionsOf,
    forgotHref,
  }: Props = $props();

  /** What a new account agrees to, where the server names its terms. */
  const terms = new TermsAgreement(() => legalOf?.());

  /** Whether the server mails a link to reset a password; false until it has said so. */
  const mails = $derived(
    optionsOf?.(undefined).then(
      (read) => read.mailEnabled === true,
      () => false,
    ),
  );

  /** Token whose `preview(token)` reported `invitation_unavailable`. */
  let unavailableToken = $state<string | undefined>(undefined);

  /** What the link shows; `undefined` for one that lets nobody in. */
  const shown = $derived.by(() => {
    const requested = token;
    if (requested === '') return Promise.resolve({ found: undefined, failed: false });
    return preview(requested).then(
      (found) => {
        if (requested === token && unavailableToken === requested) unavailableToken = undefined;
        return { found, failed: false };
      },
      (error: unknown) => {
        const unavailable = isBackendError(error) && error.reason === 'invitation_unavailable';
        if (requested === token) {
          unavailableToken = unavailable ? requested : undefined;
          if (unavailable) forgetInviteToken();
        }
        // Anything but "no such link" may pass: the page offers to try again.
        return { found: undefined, failed: !unavailable };
      },
    );
  });

  let mode = $state<'register' | 'signIn'>('register');
  let login = $state('');
  let displayName = $state('');
  let email = $state('');
  let password = $state('');
  let accountFields = $state.raw<PasswordConfirmHandle | null>(null);
  let working = $state(false);
  let problem = $state<string | undefined>(undefined);
  let fieldProblems = $state.raw<FieldProblems>({});
  /** Token that stopped letting anybody in while the page was open. */
  let goneToken = $state<string | undefined>(undefined);
  const gone = $derived(token !== '' && goneToken === token);
  nameWindow(() => [
    gone || (token !== '' && unavailableToken === token) || token === ''
      ? m.invite_unavailable_title()
      : m.invite_page_title(),
  ]);
  /** Signed in on this page with an account they had: joining is one more step, taken at once. */
  let signedIn = $state(false);
  /** The name or address a sign-in was refused for, as not confirmed yet. */
  let unconfirmed = $state<string | undefined>(undefined);
  /** The address a new account's link went to, while it waits for it. */
  let waitingFor = $state<string | undefined>(undefined);
  /** The organization of the link takes no session but one of its single sign-on. */
  let ssoOrg = $state<string | undefined>(undefined);

  /**
   * The organization to go on through the provider of: the one a refusal named, or,
   * for nobody signed in, the one the link says takes no password.
   */
  function providerOf(found: InvitationPreview): string | undefined {
    return (
      ssoOrg ?? (signedInAs === undefined && found.ssoRequired ? found.organizationId : undefined)
    );
  }

  /** The field of each form by the member of its request, a JSON Pointer. */
  const FIELDS: Record<'register' | 'signIn', Record<string, AccountField>> = {
    register: accountFieldsUnder('/account'),
    signIn: { '/email': 'login', '/password': 'password' },
  };

  async function run(
    form: 'register' | 'signIn' | undefined,
    step: (acceptedToken: string) => Promise<void>,
  ): Promise<void> {
    if (working) return;
    const acceptedToken = token;
    working = true;
    problem = undefined;
    unconfirmed = undefined;
    fieldProblems = {};
    try {
      await step(acceptedToken);
    } catch (error) {
      if (form === 'signIn' && isBackendError(error) && error.reason === 'email_unverified') {
        unconfirmed = login.trim();
      }
      if (isBackendError(error) && error.reason === 'invitation_unavailable') {
        if (acceptedToken === token) {
          forgetInviteToken();
          goneToken = acceptedToken;
        }
        return;
      }
      // Not the name or the password: the session is good, and not one it takes.
      ssoOrg = ssoOrgOf(error);
      if (ssoOrg !== undefined) return;
      const said = formProblemsOf(error, form ? FIELDS[form] : {});
      fieldProblems = said.fields;
      problem = said.problem;
      if (said.first !== undefined) {
        await tick();
        document.getElementById(`account-${said.first}`)?.focus();
      }
    } finally {
      working = false;
    }
  }

  /** Shows where an account that has one was let in. */
  function letIn(accepted: AcceptedInvitation | 'waiting'): void {
    // Who is signed in is let in at once: only a new account waits.
    if (accepted !== 'waiting') {
      forgetInviteToken();
      onJoined(accepted);
    }
  }

  /** Joins as whoever is signed in. */
  function join(): Promise<void> {
    return run(undefined, async (acceptedToken) => {
      try {
        letIn(await accept(acceptedToken));
      } catch (error) {
        // The session ended meanwhile: there is nobody to join as, and nothing
        // on this form of the page to sign in with.
        if (isSignedOut(error)) onSessionEnded();
        else throw error;
      }
    });
  }

  function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (mode === 'register') {
      return run('register', async (acceptedToken) => {
        if (accountFields && !(await accountFields.checkConfirm())) return;
        if (!(await terms.check())) return;
        if (accountFields && !(await accountFields.checkConfirm())) return;
        const address = email.trim();
        const accepted = await accept(acceptedToken, { displayName, email: address, password });
        if (accepted === 'waiting') {
          password = '';
          accountFields?.resetConfirm();
          waitingFor = email.trim();
          return;
        }
        // The account is there and let in. Should signing in fail, the form
        // to go on with is the one to sign in with, the address filled in.
        login = address;
        mode = 'signIn';
        await onSignIn(address, password);
        forgetInviteToken();
        onJoined(accepted);
      });
    }
    return run('signIn', async (acceptedToken) => {
      if (!signedIn) await onSignIn(login.trim(), password);
      signedIn = true;
      letIn(await accept(acceptedToken));
    });
  }

  /** To the single sign-on of `orgId`: the browser leaves, the button as it is. */
  async function toSso(orgId: string): Promise<void> {
    if (working) return;
    working = true;
    problem = undefined;
    try {
      await onSso(orgId);
    } catch {
      problem = m.account_oidc_failed();
      working = false;
    }
  }

  /** One form turned into the other, the focus at `at`: by default its first field. */
  async function switchTo(next: 'register' | 'signIn', at?: string): Promise<void> {
    accountFields?.resetConfirm();
    mode = next;
    terms.problem = undefined;
    signedIn = false;
    problem = undefined;
    fieldProblems = {};
    await tick();
    const first = next === 'register' ? 'account-email' : 'account-login';
    document.getElementById(at ?? first)?.focus();
  }

  /**
   * Back from waiting to the form, to register again by the link with the
   * address put right: this browser's new registration replaces the one that
   * waits. At the address.
   */
  async function signUpAgain(): Promise<void> {
    waitingFor = undefined;
    await switchTo('register', 'account-email');
  }
</script>

{#snippet invitedTo(found: InvitationPreview)}
  <h1 class="text-lg font-medium" data-testid="invite-summary">
    {#if found.containerTitle !== undefined}
      {(found.containerKind === 'wiki'
        ? m.invite_summary_wiki
        : found.containerKind === 'course'
          ? m.invite_summary_course
          : m.invite_summary_board)({
        inviter: found.inviterName,
        workspace: found.workspaceName || m.invite_workspace_unnamed(),
        board: found.containerTitle || m.invite_board_untitled(),
      })}
    {:else}
      {m.invite_summary({
        inviter: found.inviterName,
        workspace: found.workspaceName || m.invite_workspace_unnamed(),
      })}
    {/if}
  </h1>
{/snippet}

{#snippet unavailable()}
  <div class="grid gap-3 text-center" data-testid="invite-unavailable">
    <h1 class="text-lg font-medium">{m.invite_unavailable_title()}</h1>
    <p class="text-sm text-muted-foreground">{m.invite_unavailable_hint()}</p>
    <Button href={homeHref} variant="outline" class="roomy:min-h-touch">
      {m.invite_to_app()}
    </Button>
  </div>
{/snippet}

<!-- Back from the provider by the browser's "back", the page is as it was left: usable again. -->
<svelte:window
  onpageshow={(event: PageTransitionEvent) => {
    if (event.persisted) working = false;
  }}
/>

{#if waitingFor !== undefined}
  {@const address = waitingFor}
  <CheckMailPage
    email={address}
    onResend={() => onResend?.({ email: address }) ?? Promise.resolve()}
    onSignUpAgain={() => void signUpAgain()}
  />
{:else}
  <main class="grid min-h-dvh place-items-center p-4">
    <div class="grid w-full max-w-sm gap-4" data-testid="invite-page">
      <p class="text-center text-2xl font-semibold tracking-tight" translate="no">{m.app_name()}</p>
      {#await shown}
        <p class="text-center text-muted-foreground" role="status">{m.app_loading()}</p>
      {:then { found, failed }}
        {@const orgId = found ? providerOf(found) : undefined}
        {#if gone || (!found && !failed)}
          {@render unavailable()}
        {:else if !found}
          <p class="text-center" role="alert">{m.invite_load_failed()}</p>
          <Button
            class="roomy:min-h-touch"
            onclick={() => {
              location.reload();
            }}
          >
            {m.app_retry()}
          </Button>
        {:else if orgId !== undefined}
          <div class="grid gap-4 text-center" data-testid="invite-sso">
            {@render invitedTo(found)}
            <!-- Told by the link before any sign-in: nobody is signed in another way yet. -->
            <p class="text-sm text-muted-foreground">
              {ssoOrg === undefined ? m.invite_sso_required_text() : m.account_sso_required_text()}
            </p>
            <!-- In the page from the start: a live region that appears with its words is often not read. -->
            <p class="text-sm text-destructive empty:hidden" role="alert">{problem ?? ''}</p>
            <Button
              class="roomy:min-h-touch"
              disabled={working}
              onclick={() => void toSso(orgId)}
              data-testid="invite-sso-continue"
            >
              {working ? m.account_working() : m.account_sso_continue()}
            </Button>
          </div>
        {:else if signedInAs !== undefined}
          <div class="grid gap-4 text-center">
            {@render invitedTo(found)}
            <p class="text-sm text-muted-foreground">
              {m.invite_joining_as({ name: signedInAs })}
            </p>
            {#if problem}
              <p class="text-sm text-destructive" role="alert">{problem}</p>
            {/if}
            <Button
              class="roomy:min-h-touch"
              disabled={working}
              onclick={() => void join()}
              data-testid="invite-join"
            >
              {working ? m.account_working() : m.invite_join()}
            </Button>
          </div>
        {:else}
          <form
            class="grid gap-4"
            onsubmit={(event) => void submit(event)}
            data-testid={mode === 'register' ? 'invite-register-form' : 'invite-sign-in-form'}
          >
            <div class="text-center">
              {@render invitedTo(found)}
              <p class="mt-2 text-sm text-muted-foreground">
                {mode === 'register' ? m.invite_register_title() : m.invite_sign_in_title()}
              </p>
            </div>

            {#if mode === 'register'}
              <AccountFields
                bind:this={accountFields}
                bind:displayName
                bind:email
                bind:password
                problems={fieldProblems}
              />
              <TermsConsent {terms} />
            {:else}
              <InviteSignInFields
                bind:login
                bind:password
                problems={fieldProblems}
                onType={() => {
                  signedIn = false;
                }}
              />
            {/if}

            {#if problem}
              <p class="text-sm text-destructive" role="alert">{problem}</p>
            {/if}
            {#if unconfirmed !== undefined && onResend}
              {@const named = unconfirmed}
              <ResendLink onResend={() => onResend({ email: named })} />
            {/if}

            <SubmitButton {working}>
              {#if working}
                {m.account_working()}
              {:else}
                {mode === 'register' ? m.invite_register() : m.invite_sign_in()}
              {/if}
            </SubmitButton>

            {#if mode === 'signIn' && forgotHref}
              {#await mails then enabled}
                {#if enabled}
                  <a
                    href={withRecoveryEmail(forgotHref, login)}
                    class="text-center text-sm underline underline-offset-4"
                    data-testid="invite-forgot"
                  >
                    {m.reset_forgot()}
                  </a>
                {/if}
              {/await}
            {/if}

            {#if !signedIn}
              <Button
                variant="link"
                class="roomy:min-h-touch"
                disabled={working}
                onclick={() => void switchTo(mode === 'register' ? 'signIn' : 'register')}
              >
                {mode === 'register' ? m.invite_to_sign_in() : m.invite_to_register()}
              </Button>
            {/if}
          </form>
        {/if}
      {/await}
      <LegalLinks links={terms.links} class="mt-2" />
    </div>
  </main>
{/if}
