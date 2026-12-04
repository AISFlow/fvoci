<!--
  Non-intrusive top banner shown inside the signed-in shell when the server's
  active terms of service or privacy policy version differs from the account's
  recorded consent (`reconsentStatusOf`). Records explicit re-consent via
  `POST /api/v1/users/me/consent`.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { legalHref, type LegalPolicy, type ReconsentStatus } from '$lib/logic/legal-links.ts';
  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    policy: LegalPolicy;
    status: ReconsentStatus;
    onAgree: () => Promise<void>;
    inert?: boolean;
  }

  let { policy, status, onAgree, inert = false }: Props = $props();

  let working = $state(false);
  let problem = $state('');

  const termsHref = $derived(legalHref(policy.terms));
  const privacyHref = $derived(legalHref(policy.privacy));

  const summaryText = $derived.by(() => {
    if (status.termsChanged && status.privacyChanged) {
      return m.terms_reconsent_both({
        termsVersion: policy.termsVersion,
        privacyVersion: policy.privacyVersion,
      });
    }
    if (status.termsChanged) {
      return m.terms_reconsent_terms({ termsVersion: policy.termsVersion });
    }
    return m.terms_reconsent_privacy({ privacyVersion: policy.privacyVersion });
  });

  async function agree(): Promise<void> {
    if (working) return;
    working = true;
    problem = '';
    try {
      await onAgree();
    } catch {
      problem = m.terms_reconsent_failed();
    } finally {
      working = false;
    }
  }
</script>

{#if status.required}
  <section
    aria-label={m.terms_reconsent_label()}
    data-testid="reconsent-banner"
    inert={inert || undefined}
    class="shrink-0 border-b bg-muted/60 px-4 py-2.5 text-sm"
  >
    <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
      <div class="grid min-w-0 flex-1 gap-1">
        <p class="font-medium text-foreground">{summaryText}</p>
        <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
          {#if termsHref}
            <a
              href={termsHref}
              target="_blank"
              rel="noopener noreferrer"
              class="underline underline-offset-4 hover:text-foreground"
              data-testid="reconsent-terms-link"
            >
              {m.legal_terms()}<span class="sr-only"> {m.legal_new_tab()}</span>
            </a>
          {/if}
          {#if privacyHref}
            <a
              href={privacyHref}
              target="_blank"
              rel="noopener noreferrer"
              class="underline underline-offset-4 hover:text-foreground"
              data-testid="reconsent-privacy-link"
            >
              {m.legal_privacy()}<span class="sr-only"> {m.legal_new_tab()}</span>
            </a>
          {/if}
          <span>{m.terms_reconsent_age_note()}</span>
        </div>
        {#if problem}
          <p class="text-xs text-destructive" role="alert" data-testid="reconsent-problem">
            {problem}
          </p>
        {/if}
      </div>
      <Button
        type="button"
        size="sm"
        class="shrink-0 roomy:min-h-touch"
        disabled={working}
        data-testid="reconsent-agree"
        onclick={() => void agree()}
      >
        {working ? m.account_working() : m.terms_reconsent_agree()}
      </Button>
    </div>
  </section>
{/if}
