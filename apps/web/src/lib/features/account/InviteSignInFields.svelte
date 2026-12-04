<!--
  The fields to sign in with on the page of an invitation: the email address
  and the password of an account that exists. What is wrong with either is said
  beside it; typing in either says so, for a sign-in made is not made again for
  other words.
-->
<script lang="ts">
  import PasswordInput from '$lib/components/password/PasswordInput.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import type { FieldProblems } from './problems.ts';

  interface Props {
    login: string;
    password: string;
    /** What is wrong with each field, said beside it. */
    problems: FieldProblems;
    /** Either field was typed in. */
    onType: () => void;
  }

  let { login = $bindable(), password = $bindable(), problems, onType }: Props = $props();
</script>

{#snippet problemOf(field: 'login' | 'password')}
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
  <Label for="account-login">{m.account_login()}</Label>
  <Input
    id="account-login"
    type="email"
    name="email"
    bind:value={login}
    oninput={onType}
    autocomplete="email"
    autocapitalize="none"
    autocorrect="off"
    spellcheck={false}
    required
    aria-invalid={problems.login ? 'true' : undefined}
    aria-describedby={problems.login ? 'account-login-problem' : undefined}
    class="roomy:h-touch roomy:text-base"
  />
  {@render problemOf('login')}
</div>
<div class="grid gap-1.5">
  <Label for="account-password">{m.account_password()}</Label>
  <PasswordInput
    id="account-password"
    name="password"
    bind:value={password}
    oninput={onType}
    autocomplete="current-password"
    required
    ariaInvalid={problems.password ? 'true' : undefined}
    ariaDescribedby={problems.password ? 'account-password-problem' : undefined}
  />
  {@render problemOf('password')}
</div>
