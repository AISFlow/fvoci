<!--
  The box a registration checks where the server names the pages of its terms
  (terms-agreement.svelte.ts): its person is 14 or older and agrees to them,
  which the pages linked under the form are. Nothing where the server names
  none.

  The box is not `required`: the form checks it as the registration is sent,
  so that what is said of it is the form's own words, said here, beside it. A
  screen reader is still told it is required (`aria-required`).
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';

  import { CONSENT_ID, type TermsAgreement } from './terms-agreement.svelte.ts';

  interface Props {
    terms: TermsAgreement;
  }

  let { terms }: Props = $props();

  /** What the box says: the pages the server names, and the age. */
  const said = $derived(
    terms.links.terms && terms.links.privacy
      ? m.account_consent_both()
      : terms.links.terms
        ? m.account_consent_terms()
        : m.account_consent_privacy(),
  );
</script>

{#if terms.asked}
  <div class="grid gap-1.5" data-testid="terms-consent">
    <label class="flex items-start gap-3 text-sm roomy:min-h-touch roomy:items-center">
      <input
        id={CONSENT_ID}
        name="consent"
        type="checkbox"
        aria-required="true"
        bind:checked={terms.agreed}
        onchange={() => {
          terms.changed();
        }}
        aria-invalid={terms.problem ? 'true' : undefined}
        aria-describedby={terms.problem ? `${CONSENT_ID}-problem` : undefined}
        class="mt-0.5 size-4 shrink-0 accent-primary roomy:mt-0"
        data-testid="terms-consent-box"
      />
      <span>{said}</span>
    </label>
    {#if terms.problem}
      <p
        id="{CONSENT_ID}-problem"
        class="text-sm text-destructive"
        role="alert"
        data-testid="problem-consent"
      >
        {terms.problem}
      </p>
    {/if}
  </div>
{/if}
