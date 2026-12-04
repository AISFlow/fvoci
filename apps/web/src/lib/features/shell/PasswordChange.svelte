<!--
  Changing the reader's password, in the settings. Folded until asked for:
  the current password, the new one with live PIPA guidance, and a second
  confirmation field. Once it is changed, the reader's other sessions are
  over, and this one goes on; the form folds and the focus goes back to its
  button.
-->
<script lang="ts">
  import { tick } from 'svelte';

  import NewPasswordFields from '$lib/components/password/NewPasswordFields.svelte';
  import PasswordInput from '$lib/components/password/PasswordInput.svelte';
  import { focusBack } from '$lib/focus.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { PasswordConfirmHandle } from '$lib/logic/password-policy.ts';
  import SubmitButton from '$lib/components/submit-button/SubmitButton.svelte';
  import { Button } from '$lib/ui/button/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import { passwordProblemOf, type PasswordProblem } from './password-change.ts';

  interface Props {
    onChange: (oldPassword: string, newPassword: string) => Promise<void>;
    username?: string | undefined;
    email?: string | undefined;
  }

  let { onChange, username, email }: Props = $props();

  const uid = $props.id();
  let open = $state(false);
  let current = $state('');
  let next = $state('');
  let working = $state(false);
  let problem = $state.raw<PasswordProblem | undefined>(undefined);
  let done = $state(false);
  let toggle = $state<HTMLElement | null>(null);
  let currentField = $state<HTMLInputElement | null>(null);
  let nextField = $state<HTMLInputElement | null>(null);
  let passwordFields = $state.raw<PasswordConfirmHandle | null>(null);

  function fold(): void {
    passwordFields?.resetConfirm();
    open = false;
    current = '';
    next = '';
    problem = undefined;
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (working) return;
    problem = undefined;
    done = false;
    if (passwordFields && !(await passwordFields.checkConfirm())) return;
    // The fields and the button are off while it is sent, and a browser takes the focus from them.
    const from = document.activeElement;
    working = true;
    try {
      await onChange(current, next);
      fold();
      done = true;
      toggle?.focus();
    } catch (error) {
      problem = passwordProblemOf(error, next);
      working = false;
      await tick();
      // The field the refusal is about, or back to where the focus was.
      (problem.field === 'current'
        ? currentField
        : problem.field === 'next'
          ? nextField
          : focusBack(from, currentField)
      )?.focus();
    } finally {
      working = false;
    }
  }
</script>

<div class="grid gap-3 border-t pt-4" data-testid="password-change">
  <div class="flex min-h-8 items-center gap-3 roomy:min-h-touch">
    <span class="min-w-0 flex-1 font-medium">{m.account_password_change()}</span>
    <Button
      bind:ref={toggle}
      variant="outline"
      class="roomy:min-h-touch"
      aria-expanded={open}
      aria-controls={open ? `${uid}-form` : undefined}
      onclick={() => {
        if (open) fold();
        else open = true;
        done = false;
      }}
    >
      {open ? m.shared_cancel() : m.account_password_change()}
    </Button>
  </div>

  <!-- In the page from the start: a live region that appears with its words is often not read. -->
  <p class="text-sm text-muted-foreground empty:hidden" role="status">
    {done ? m.account_password_changed() : ''}
  </p>

  {#if open}
    <form id="{uid}-form" class="grid gap-3" onsubmit={(event) => void submit(event)}>
      <div class="grid gap-1.5">
        <Label for="{uid}-current">{m.account_password_current()}</Label>
        <PasswordInput
          bind:ref={currentField}
          id="{uid}-current"
          bind:value={current}
          autocomplete="current-password"
          required
          disabled={working}
          ariaInvalid={problem?.field === 'current' ? 'true' : undefined}
          ariaDescribedby={problem?.field === 'current' ? `${uid}-problem` : undefined}
        />
      </div>
      <NewPasswordFields
        bind:this={passwordFields}
        bind:ref={nextField}
        id="{uid}-new"
        label={m.account_password_new()}
        bind:value={next}
        {username}
        {email}
        disabled={working}
        ariaInvalid={problem?.field === 'next' ? 'true' : undefined}
        externalProblemId={problem?.field === 'next' ? `${uid}-problem` : undefined}
      />
      {#if problem}
        <p id="{uid}-problem" class="text-sm text-destructive" role="alert">{problem.text}</p>
      {/if}
      <SubmitButton {working} class="justify-self-start">
        {working ? m.account_working() : m.account_password_save()}
      </SubmitButton>
    </form>
  {/if}
</div>
