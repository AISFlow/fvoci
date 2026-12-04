<!--
  Reusable new-password entry group: primary password input with show/hide
  toggle, live Korean PIPA password-rule checklist (icon + text, semantic
  theme tokens only), and second confirmation input with live match/mismatch
  feedback plus pre-submit guard (`checkConfirm`).
-->
<script lang="ts">
  import { tick } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { evaluatePassword, type PasswordInputHandle } from '$lib/logic/password-policy.ts';
  import { Label } from '$lib/ui/label/index.js';

  import PasswordInput from './PasswordInput.svelte';

  interface Props {
    id: string;
    label: string;
    value: string;
    ref?: HTMLInputElement | null;
    name?: string | undefined;
    confirmName?: string | undefined;
    inputTestid?: string | undefined;
    username?: string | undefined;
    email?: string | undefined;
    disabled?: boolean | undefined;
    /** Field-level error rendered directly under the primary input. */
    problem?: string | undefined;
    problemTestid?: string | undefined;
    /** External error element ID when rendered elsewhere by the parent form. */
    externalProblemId?: string | undefined;
    ariaInvalid?: 'true' | undefined;
  }

  let {
    id,
    label,
    value = $bindable(),
    ref = $bindable(null),
    name,
    confirmName,
    inputTestid,
    username,
    email,
    disabled,
    problem,
    problemTestid,
    externalProblemId,
    ariaInvalid,
  }: Props = $props();

  let confirmValue = $state('');
  let mismatchSubmitted = $state(false);
  let confirmBlurred = $state(false);
  let confirmRef = $state<HTMLInputElement | null>(null);
  let primaryInput: PasswordInputHandle | null = null;
  let confirmInput: PasswordInputHandle | null = null;

  const evaluation = $derived(evaluatePassword(value, { username, email }));
  const ruleClassesMet = $derived(
    value.length > 0 && evaluation.hasLengthAndClasses && evaluation.withinMaxBytes,
  );
  const ruleDistinctMet = $derived(
    value.length > 0 &&
      evaluation.hasNoFourRepeats &&
      evaluation.notMatchesIdentity &&
      evaluation.noControlChars,
  );

  const confirmId = $derived(`${id}-confirm`);
  const rulesId = $derived(`${id}-rules`);
  const ownProblemId = $derived(`${id}-problem`);
  const confirmProblemId = $derived(`${confirmId}-problem`);
  const confirmMatchId = $derived(`${confirmId}-match`);

  const hasMismatch = $derived(
    value !== confirmValue &&
      (mismatchSubmitted ||
        (confirmValue.length > 0 && (confirmBlurred || !value.startsWith(confirmValue)))),
  );
  const hasMatch = $derived(confirmValue.length > 0 && value === confirmValue);

  const primaryDescribedBy = $derived(
    [problem ? ownProblemId : undefined, externalProblemId, rulesId]
      .filter((part): part is string => part !== undefined)
      .join(' ') || undefined,
  );

  const confirmDescribedBy = $derived(
    hasMismatch ? confirmProblemId : hasMatch ? confirmMatchId : undefined,
  );

  function syncMatch(): void {
    if (value === confirmValue) mismatchSubmitted = false;
  }

  export function resetConfirm(): void {
    confirmValue = '';
    mismatchSubmitted = false;
    confirmBlurred = false;
    primaryInput?.hide();
    confirmInput?.hide();
  }

  export async function checkConfirm(): Promise<boolean> {
    if (value === confirmValue) return true;
    mismatchSubmitted = true;
    await tick();
    confirmRef?.focus();
    return false;
  }
</script>

<div class="grid gap-1.5">
  <Label for={id}>{label}</Label>
  <PasswordInput
    bind:this={primaryInput}
    bind:ref
    {id}
    {name}
    dataTestid={inputTestid}
    bind:value
    autocomplete="new-password"
    required
    {disabled}
    ariaInvalid={problem ? 'true' : ariaInvalid}
    ariaDescribedby={primaryDescribedBy}
    oninput={syncMatch}
  />
  {#if problem}
    <p id={ownProblemId} class="text-sm text-destructive" role="alert" data-testid={problemTestid}>
      {problem}
    </p>
  {/if}
  <ul id={rulesId} class="grid gap-1 text-xs" data-testid="password-rules">
    <li
      class={[
        'flex min-w-0 items-start gap-1.5',
        ruleClassesMet ? 'font-medium text-foreground' : 'text-muted-foreground',
      ]}
      data-testid="password-rule-classes"
    >
      <span class="shrink-0 font-mono" aria-hidden="true">{ruleClassesMet ? '✓' : '•'}</span>
      <span class="sr-only">
        {ruleClassesMet ? m.account_password_rule_met() : m.account_password_rule_unmet()}:
      </span>
      <span class="min-w-0 break-words">{m.account_password_rule_classes()}</span>
    </li>
    <li
      class={[
        'flex min-w-0 items-start gap-1.5',
        ruleDistinctMet ? 'font-medium text-foreground' : 'text-muted-foreground',
      ]}
      data-testid="password-rule-distinct"
    >
      <span class="shrink-0 font-mono" aria-hidden="true">{ruleDistinctMet ? '✓' : '•'}</span>
      <span class="sr-only">
        {ruleDistinctMet ? m.account_password_rule_met() : m.account_password_rule_unmet()}:
      </span>
      <span class="min-w-0 break-words">{m.account_password_rule_distinct()}</span>
    </li>
  </ul>
</div>

<div class="grid gap-1.5">
  <Label for={confirmId}>{m.account_password_confirm()}</Label>
  <PasswordInput
    bind:this={confirmInput}
    bind:ref={confirmRef}
    id={confirmId}
    name={confirmName}
    bind:value={confirmValue}
    autocomplete="new-password"
    ariaRequired="true"
    {disabled}
    ariaInvalid={hasMismatch ? 'true' : undefined}
    ariaDescribedby={confirmDescribedBy}
    oninput={syncMatch}
    onblur={() => {
      confirmBlurred = true;
    }}
  />
  {#if hasMismatch}
    <p
      id={confirmProblemId}
      class="text-sm text-destructive"
      role={mismatchSubmitted ? 'alert' : undefined}
      aria-live={mismatchSubmitted ? undefined : 'polite'}
      data-testid="problem-password-confirm"
    >
      {m.account_password_mismatch()}
    </p>
  {:else if hasMatch}
    <p
      id={confirmMatchId}
      class="text-xs font-medium text-foreground"
      data-testid="password-confirm-match"
    >
      ✓ {m.account_password_matched()}
    </p>
  {/if}
</div>
