<!--
  The fields of a new account: the email address it signs in at, the name to
  be shown by (optional) and the password. The handle others @mention it by is
  made by the server of the address, and changed in the settings. The page that
  starts an organization and the page of an invitation both make an account
  with them. What is typed as a name or an address is left as typed: no capital
  first letter, no correction, no spelling marks.

  The length of a password is the server's to check (it counts characters, a
  browser's `minlength` counts UTF-16 units).
-->
<script lang="ts">
  import NewPasswordFields from '$lib/components/password/NewPasswordFields.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { deriveHandleBase, type PasswordConfirmHandle } from '$lib/logic/password-policy.ts';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import type { FieldProblems } from './problems.ts';

  interface Props {
    displayName: string;
    email: string;
    password: string;
    /** What is wrong with each field, said beside it. */
    problems: FieldProblems;
  }

  let {
    displayName = $bindable(),
    email = $bindable(),
    password = $bindable(),
    problems,
  }: Props = $props();

  let passwordFields: PasswordConfirmHandle | null = null;
  /** The handle the account is given, chose it none: a password may not be it either. */
  const madeHandle = $derived(deriveHandleBase(email));

  export function resetConfirm(): void {
    passwordFields?.resetConfirm();
  }

  export async function checkConfirm(): Promise<boolean> {
    return (await passwordFields?.checkConfirm()) ?? true;
  }
</script>

{#snippet problemOf(field: 'displayName' | 'email')}
  {#if problems[field]}
    <p
      id="account-{field}-problem"
      class="text-sm text-destructive"
      role="alert"
      data-testid="problem-{field}"
    >
      {problems[field]}
    </p>
  {/if}
{/snippet}

<div class="grid gap-1.5">
  <Label for="account-email">{m.account_email()}</Label>
  <Input
    id="account-email"
    name="email"
    type="email"
    bind:value={email}
    autocomplete="email"
    autocapitalize="none"
    autocorrect="off"
    spellcheck={false}
    required
    aria-invalid={problems.email ? 'true' : undefined}
    aria-describedby={problems.email ? 'account-email-problem' : undefined}
    class="roomy:h-touch roomy:text-base"
  />
  {@render problemOf('email')}
</div>
<div class="grid gap-1.5">
  <Label for="account-displayName">{m.account_display_name()}</Label>
  <Input
    id="account-displayName"
    name="displayName"
    bind:value={displayName}
    autocomplete="name"
    aria-invalid={problems.displayName ? 'true' : undefined}
    aria-describedby={problems.displayName
      ? 'account-displayName-problem account-displayName-hint'
      : 'account-displayName-hint'}
    class="roomy:h-touch roomy:text-base"
  />
  {@render problemOf('displayName')}
  <p id="account-displayName-hint" class="text-xs text-muted-foreground">
    {m.account_display_name_hint()}
  </p>
</div>
<NewPasswordFields
  bind:this={passwordFields}
  id="account-password"
  name="password"
  confirmName="confirmPassword"
  label={m.account_password()}
  bind:value={password}
  username={madeHandle}
  {email}
  problem={problems.password}
  problemTestid="problem-password"
/>
