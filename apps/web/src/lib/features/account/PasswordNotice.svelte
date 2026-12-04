<!--
  The notice for an account that signs in through its organization's provider
  only, in its own space: why to set a password (should that sign-in stop
  working, nothing else opens the own space; once set, the own space opens
  only with it), and the password set from here (`onSet`). It does not take
  the focus: it stands at the foot of the pane, and the page goes on.

  A session too old to vouch for the account is refused: the notice says to
  sign in through the provider again and offers that (`onSignInAgain`, which
  comes back to the page). "Don't show again" closes it for good
  (`onDismiss`); set, it says how to sign in from now on and closes: at the
  account's email address, or, for an account that has none of its own yet
  (the provider's is its identity's), once it adds one in the settings.
-->
<script lang="ts">
  import { tick } from 'svelte';

  import KeyRoundIcon from '@lucide/svelte/icons/key-round';

  import NewPasswordFields from '$lib/components/password/NewPasswordFields.svelte';
  import { focusBack } from '$lib/focus.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { PasswordConfirmHandle } from '$lib/logic/password-policy.ts';
  import SubmitButton from '$lib/components/submit-button/SubmitButton.svelte';
  import { Button } from '$lib/ui/button/index.js';

  import { setPasswordProblemOf, type SetPasswordProblem } from './password-notice.ts';

  interface Props {
    /** The account's handle, which the password may not be. */
    username: string;
    /**
     * The account's own email address, which the password may not be either, and
     * where it signs in with it; empty or left out where it has none yet.
     */
    email?: string | undefined;
    /** Sets the account's first password; a refusal rejects. */
    onSet: (password: string) => Promise<void>;
    /** Sends the browser through the provider and back; left out where none is known. */
    onSignInAgain?: (() => Promise<void>) | undefined;
    /** Closes the notice for good. */
    onDismiss: () => void;
    /** Closes the notice once it has said that the password is set. */
    onClose: () => void;
  }

  let { username, email, onSet, onSignInAgain, onDismiss, onClose }: Props = $props();

  const uid = $props.id();
  let password = $state('');
  let working = $state(false);
  let problem = $state.raw<SetPasswordProblem | undefined>(undefined);
  let done = $state(false);
  let field = $state<HTMLInputElement | null>(null);
  let closeButton = $state<HTMLElement | null>(null);
  let passwordFields = $state.raw<PasswordConfirmHandle | null>(null);

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (working) return;
    problem = undefined;
    if (passwordFields && !(await passwordFields.checkConfirm())) return;
    // The fields and buttons are off while it is sent, and a browser takes the focus from them.
    const from = document.activeElement;
    working = true;
    try {
      await onSet(password);
      password = '';
      passwordFields?.resetConfirm();
      done = true;
      working = false;
      await tick();
      closeButton?.focus();
    } catch (error) {
      problem = setPasswordProblemOf(error);
      working = false;
      // The field again, closing where the form gave way, or back to where the focus was.
      await tick();
      (problem.field ? field : problem.had ? closeButton : focusBack(from, field))?.focus();
    } finally {
      working = false;
    }
  }

  async function signInAgain(): Promise<void> {
    if (!onSignInAgain || working) return;
    const from = document.activeElement;
    working = true;
    try {
      // Started, the browser is leaving for the provider: the notice stays busy.
      await onSignInAgain();
    } catch {
      problem = { text: m.account_oidc_failed(), field: false, again: true, had: false };
      working = false;
      await tick();
      focusBack(from, field)?.focus();
    }
  }
</script>

<section
  class="grid min-h-0 w-full max-w-md gap-3 overflow-y-auto overscroll-contain rounded-lg border bg-popover p-4 text-popover-foreground shadow-lg"
  aria-labelledby="{uid}-title"
  data-testid="password-notice"
>
  <h2 id="{uid}-title" class="flex items-center gap-2 font-semibold">
    <KeyRoundIcon class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
    {m.password_notice_title()}
  </h2>
  {#if done || problem?.had}
    <p class="text-sm" role="status" data-testid="password-notice-done">
      {#if !done}
        {m.password_notice_already()}
      {:else if email}
        {m.password_notice_done({ email })}
      {:else}
        {m.password_notice_done_no_email()}
      {/if}
    </p>
    <Button bind:ref={closeButton} class="justify-self-end roomy:min-h-touch" onclick={onClose}>
      {m.ui_close()}
    </Button>
  {:else}
    <p class="text-sm text-muted-foreground">{m.password_notice_text()}</p>
    <form class="grid gap-2" onsubmit={(event) => void submit(event)}>
      <NewPasswordFields
        bind:this={passwordFields}
        bind:ref={field}
        id="{uid}-password"
        inputTestid="password-notice-field"
        label={m.account_password_new()}
        bind:value={password}
        {username}
        {email}
        disabled={working}
        ariaInvalid={problem?.field ? 'true' : undefined}
        externalProblemId={problem ? `${uid}-problem` : undefined}
      />
      <p
        id="{uid}-problem"
        class="text-sm text-destructive empty:hidden"
        role="alert"
        data-testid="password-notice-problem"
      >
        {problem?.text ?? ''}
      </p>
      {#if problem?.again && onSignInAgain}
        <Button
          type="button"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={working}
          data-testid="password-notice-provider"
          onclick={() => void signInAgain()}
        >
          {m.password_notice_to_provider()}
        </Button>
      {/if}
      <div class="flex flex-wrap justify-end gap-2">
        <Button
          type="button"
          variant="ghost"
          class="roomy:min-h-touch"
          disabled={working}
          data-testid="password-notice-dismiss"
          onclick={onDismiss}
        >
          {m.password_notice_dismiss()}
        </Button>
        <SubmitButton {working}>
          {working ? m.account_working() : m.password_notice_set()}
        </SubmitButton>
      </div>
    </form>
  {/if}
</section>
