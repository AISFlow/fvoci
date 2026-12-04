<!--
  The signals of accounting and audit risk among the changes, each with how
  many changed sections carry it: going concern, contingencies, changes of
  accounting policies and estimates, key and critical audit matters, related
  parties. Words with counts, never colour alone.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';

  import { RISK_KINDS, type RiskKind } from './compare/risk.ts';
  import { riskWords } from './words.ts';

  interface Props {
    radar: Record<RiskKind, number>;
  }

  let { radar }: Props = $props();

  const uid = $props.id();
  const words = $derived(riskWords());
  const found = $derived(RISK_KINDS.filter((kind) => radar[kind] > 0));
</script>

<section class="grid gap-1.5" aria-labelledby="{uid}-radar" data-testid="filing-radar">
  <h3 id="{uid}-radar" class="text-sm font-semibold">{m.filing_risk_title()}</h3>
  {#if found.length === 0}
    <p class="text-sm text-muted-foreground">{m.filing_risk_none()}</p>
  {:else}
    <ul class="signals">
      {#each found as kind (kind)}
        <li class="signal" data-risk={kind}>
          <span>{words[kind]}</span>
          <strong>{radar[kind]}</strong>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .signals {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .signal {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 0.125rem 0.625rem;
    font-size: 0.8125rem;
    background-color: var(--option-orange);
    color: var(--foreground);
  }

  .signal[data-risk='going-concern'],
  .signal[data-risk='contingency'] {
    background-color: var(--option-red);
  }

  .signal[data-risk='audit-matter'] {
    background-color: var(--option-purple);
  }

  .signal[data-risk='related-party'] {
    background-color: var(--option-blue);
  }
</style>
