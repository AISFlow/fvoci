<script lang="ts">
  import { startPasswordRecovery } from './backend.ts';
  import { forgetFragmentToken } from '$lib/fragment-token.ts';
  import RequestPasswordPage from '$lib/features/account/RequestPasswordPage.svelte';
  import ResetPasswordPage from '$lib/features/account/ResetPasswordPage.svelte';
  import { getLocale } from '$lib/i18n/paraglide/runtime.js';
  import { isBackendError } from '$lib/state/backend.ts';
  import { emailOfForgotPassword } from '$lib/logic/recovery-links.ts';
  import type { Router } from './router.svelte.ts';

  const SCOPE = 'reset-password';

  let { router }: { router: Router } = $props();
  const recovery = startPasswordRecovery();
  const isForgot = $derived(router.route.kind === 'passwordForgot');
  const available = $derived(
    isForgot ? recovery.then((client) => client.available()) : Promise.resolve(false),
  );
  /**
   * The address the page asking for a link was opened with (`#email=`, from
   * the sign-in form), taken out of the address bar and the history at once:
   * it is filled in, and kept nowhere else.
   */
  function takeForgotEmail(): string {
    if (router.route.kind !== 'passwordForgot') return '';
    const email = emailOfForgotPassword(location.hash);
    if (location.hash !== '') {
      history.replaceState(history.state, '', `${location.pathname}${location.search}`);
    }
    return email;
  }
  let forgotEmail = $state(takeForgotEmail());
  async function request(email: string): Promise<void> {
    await (await recovery).request(email, getLocale());
  }
  function onhashchange(): void {
    if (isForgot) forgotEmail = takeForgotEmail();
  }

  async function complete(secret: string, password: string): Promise<void> {
    try {
      await (await recovery).complete(secret, password);
      forgetFragmentToken(SCOPE);
    } catch (error) {
      if (isBackendError(error) && error.errors.some((entry) => entry.pointer === '/token')) {
        forgetFragmentToken(SCOPE);
      }
      throw error;
    }
  }
</script>

<svelte:window {onhashchange} />
{#if isForgot}
  <RequestPasswordPage {available} {request} email={forgotEmail} homeHref={router.href({})} />
{:else}
  {#key router.fragment}
    <ResetPasswordPage token={router.fragment.token} homeHref={router.href({})} {complete} />
  {/key}
{/if}
