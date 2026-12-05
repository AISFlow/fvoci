<script lang="ts">
  import { tick } from 'svelte';

  import NewPasswordFields from '$lib/components/password/NewPasswordFields.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { PasswordConfirmHandle } from '$lib/logic/password-policy.ts';
  import { nameWindow } from '$lib/layout/window-title.svelte.ts';
  import { isBackendError } from '$lib/state/backend.ts';
  import SubmitButton from '$lib/components/submit-button/SubmitButton.svelte';
  import { formProblemsOf } from './problems.ts';

  let {
    token,
    homeHref,
    complete,
  }: {
    token: string;
    homeHref: string;
    complete: (token: string, password: string) => Promise<void>;
  } = $props();

  let password = $state('');
  let passwordRef = $state<HTMLInputElement | null>(null);
  let passwordFields = $state.raw<PasswordConfirmHandle | null>(null);
  nameWindow(() => [m.reset_title()]);
  let working = $state(false);
  let done = $state(false);
  let fieldProblem = $state<string | undefined>(undefined);
  let problem = $state<string | undefined>(undefined);

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (working || done) return;
    fieldProblem = undefined;
    problem = undefined;
    if (passwordFields && !(await passwordFields.checkConfirm())) return;
    working = true;
    try {
      await complete(token, password);
      password = '';
      passwordFields?.resetConfirm();
      done = true;
      history.replaceState(null, '', location.pathname);
    } catch (error) {
      if (isBackendError(error) && error.errors.some((entry) => entry.pointer === '/token')) {
        problem = m.reset_invalid();
      } else {
        const refused = formProblemsOf(error, { '/password': 'password' });
        fieldProblem = refused.fields.password;
        problem = fieldProblem ? undefined : refused.problem;
        if (fieldProblem) {
          working = false;
          await tick();
          passwordRef?.focus();
        }
      }
    } finally {
      working = false;
    }
  }
</script>

<main class="grid min-h-dvh place-items-center p-4">
  <div class="grid w-full max-w-sm gap-4">
    <div class="text-center">
      <p class="text-2xl font-semibold tracking-tight" translate="no">{m.app_name()}</p>
      <h1 class="mt-2 text-lg font-medium">{m.reset_title()}</h1>
    </div>
    {#if done}
      <p role="status">{m.reset_done()}</p>
    {:else if !token}
      <p role="alert">{m.reset_invalid()}</p>
    {:else}
      <form
        class="grid gap-4"
        onsubmit={(event) => void submit(event)}
        data-testid="reset-password-form"
      >
        <NewPasswordFields
          bind:this={passwordFields}
          bind:ref={passwordRef}
          id="reset-password"
          label={m.reset_password()}
          bind:value={password}
          disabled={working}
          problem={fieldProblem}
          problemTestid="problem-password"
        />
        {#if problem}
          <p id="reset-problem" class="text-sm text-destructive" role="alert">
            {problem}
          </p>
        {/if}
        <SubmitButton {working}>{m.reset_submit()}</SubmitButton>
      </form>
    {/if}
    <a href={homeHref} class="text-center text-sm underline underline-offset-4">
      {m.reset_sign_in()}
    </a>
  </div>
</main>
