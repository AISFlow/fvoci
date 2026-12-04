<!--
  Tab 1 of `/admin`: operational overview counters, monthly access-log inspection
  sign-off (`POST /api/v1/operator/registers/audit/inspect`), and active Terms of
  Service / Privacy Policy version management (`PUT /api/v1/operator/policies`).
-->
<script lang="ts">
  import CheckCircle2Icon from '@lucide/svelte/icons/check-circle-2';
  import FileCheck2Icon from '@lucide/svelte/icons/file-check-2';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';
  import { Badge } from '$lib/ui/badge/index.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import { formatOperatorTimestamp, operatorErrorMessage } from './operator-export.ts';

  interface Props {
    store: OperatorAdminStore;
    locale: string;
    timeZone: string;
  }

  let { store, locale, timeZone }: Props = $props();

  const uid = $props.id();

  let inspectNote = $state('');
  let inspecting = $state(false);
  let inspectStatus = $state('');
  let inspectProblem = $state('');

  const overview = $derived(store.overview);
  const activeTermsVersion = $derived(overview?.termsVersion ?? '');
  const activePrivacyVersion = $derived(overview?.privacyVersion ?? '');

  let termsVersion = $derived(activeTermsVersion);
  let privacyVersion = $derived(activePrivacyVersion);
  let policyReason = $state('');
  let savingPolicies = $state(false);
  let policyStatus = $state('');
  let policyProblem = $state('');

  async function submitInspect(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (inspecting || !store.latestUninspectedId) return;
    inspecting = true;
    inspectStatus = '';
    inspectProblem = '';
    try {
      const result = await store.inspectAudit(inspectNote.trim());
      if (result) {
        inspectNote = '';
        inspectStatus = m.operator_inspect_done({ count: result.inspectedCount });
      }
    } catch (error) {
      inspectProblem = operatorErrorMessage(error);
    } finally {
      inspecting = false;
    }
  }

  async function submitPolicies(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (savingPolicies) return;
    const trimmedReason = policyReason.trim();
    if (trimmedReason === '') {
      policyProblem = m.operator_reason_required();
      return;
    }
    savingPolicies = true;
    policyStatus = '';
    policyProblem = '';
    try {
      const updated = await store.updatePolicies(
        termsVersion.trim(),
        privacyVersion.trim(),
        trimmedReason,
      );
      if (updated) {
        termsVersion = updated.termsVersion;
        privacyVersion = updated.privacyVersion;
        policyReason = '';
        policyStatus = m.operator_policies_saved();
      }
    } catch (error) {
      policyProblem = operatorErrorMessage(error);
    } finally {
      savingPolicies = false;
    }
  }
</script>

{#if overview}
  <div class="grid gap-6" data-testid="operator-overview-tab">
    <section class="grid grid-cols-2 gap-3 sm:grid-cols-4" aria-label={m.operator_metrics_label()}>
      <div class="grid gap-1 rounded-lg border bg-card p-4" data-testid="metric-active-users">
        <span class="text-xs text-muted-foreground">{m.operator_metric_active_users()}</span>
        <span class="text-2xl font-semibold tabular-nums">{overview.activeUserCount}</span>
      </div>
      <div class="grid gap-1 rounded-lg border bg-card p-4" data-testid="metric-shared-orgs">
        <span class="text-xs text-muted-foreground">{m.operator_metric_shared_orgs()}</span>
        <span class="text-2xl font-semibold tabular-nums">{overview.sharedOrganizationCount}</span>
      </div>
      <div class="grid gap-1 rounded-lg border bg-card p-4" data-testid="metric-suspended-users">
        <span class="text-xs text-muted-foreground">{m.operator_metric_suspended_users()}</span>
        <span class="text-2xl font-semibold tabular-nums">{overview.suspendedUserCount}</span>
      </div>
      <div class="grid gap-1 rounded-lg border bg-card p-4" data-testid="metric-pending-deletion">
        <span class="text-xs text-muted-foreground">{m.operator_metric_pending_deletion()}</span>
        <span class="text-2xl font-semibold tabular-nums">{overview.pendingDeletionUserCount}</span>
      </div>
    </section>

    <div class="grid gap-6 lg:grid-cols-2">
      <section
        class="grid content-start gap-4 rounded-lg border bg-card p-5"
        aria-labelledby="{uid}-inspect-title"
      >
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="grid gap-1">
            <h2 id="{uid}-inspect-title" class="flex items-center gap-2 text-base font-semibold">
              <CheckCircle2Icon class="size-4 text-muted-foreground" aria-hidden="true" />
              <span>{m.operator_inspect_title()}</span>
            </h2>
            <p class="text-xs text-muted-foreground">
              {m.operator_inspect_last({
                when: formatOperatorTimestamp(
                  overview.lastAuditInspectedAt,
                  locale,
                  timeZone,
                  m.operator_never(),
                ),
              })}
            </p>
          </div>
          <Badge
            variant={overview.uninspectedAuditCount > 0 ? 'destructive' : 'secondary'}
            data-testid="operator-uninspected-badge"
          >
            {m.operator_uninspected_badge({ count: overview.uninspectedAuditCount })}
          </Badge>
        </div>

        <p class="text-sm text-muted-foreground">{m.operator_inspect_description()}</p>

        <form class="grid gap-3" onsubmit={(event) => void submitInspect(event)}>
          <div class="grid gap-1.5">
            <Label for="{uid}-inspect-note">{m.operator_inspect_note_label()}</Label>
            <Textarea
              id="{uid}-inspect-note"
              bind:value={inspectNote}
              rows={2}
              placeholder={m.operator_inspect_note_placeholder()}
              data-testid="operator-inspect-note"
            />
          </div>
          <div class="flex flex-wrap items-center gap-3">
            <Button
              type="submit"
              class="roomy:min-h-touch"
              disabled={inspecting ||
                overview.uninspectedAuditCount === 0 ||
                !store.latestUninspectedId}
              data-testid="operator-inspect-submit"
            >
              {inspecting ? m.operator_working() : m.operator_inspect_submit()}
            </Button>
          </div>
          {#if inspectStatus}
            <p
              class="text-sm text-muted-foreground"
              role="status"
              data-testid="operator-inspect-status"
            >
              {inspectStatus}
            </p>
          {/if}
          {#if inspectProblem}
            <p class="text-sm text-destructive" role="alert" data-testid="operator-inspect-problem">
              {inspectProblem}
            </p>
          {/if}
        </form>
      </section>

      <section
        class="grid content-start gap-4 rounded-lg border bg-card p-5"
        aria-labelledby="{uid}-policies-title"
      >
        <div class="grid gap-1">
          <h2 id="{uid}-policies-title" class="flex items-center gap-2 text-base font-semibold">
            <FileCheck2Icon class="size-4 text-muted-foreground" aria-hidden="true" />
            <span>{m.operator_policies_title()}</span>
          </h2>
          <p class="text-xs text-muted-foreground">
            {m.operator_policies_updated({
              when: formatOperatorTimestamp(
                overview.policyUpdatedAt,
                locale,
                timeZone,
                m.operator_never(),
              ),
            })}
          </p>
        </div>

        <p class="text-sm text-muted-foreground">{m.operator_policies_description()}</p>

        <form class="grid gap-3" onsubmit={(event) => void submitPolicies(event)}>
          <div class="grid gap-3 sm:grid-cols-2">
            <div class="grid gap-1.5">
              <Label for="{uid}-terms">{m.operator_policies_terms_version()}</Label>
              <Input
                id="{uid}-terms"
                bind:value={termsVersion}
                placeholder="2026-04-01"
                data-testid="operator-terms-version"
                class="roomy:h-touch roomy:text-base"
              />
            </div>
            <div class="grid gap-1.5">
              <Label for="{uid}-privacy">{m.operator_policies_privacy_version()}</Label>
              <Input
                id="{uid}-privacy"
                bind:value={privacyVersion}
                placeholder="2026-04-01"
                data-testid="operator-privacy-version"
                class="roomy:h-touch roomy:text-base"
              />
            </div>
          </div>
          <div class="grid gap-1.5">
            <Label for="{uid}-policy-reason">{m.operator_reason_label()}</Label>
            <Input
              id="{uid}-policy-reason"
              bind:value={policyReason}
              required
              placeholder={m.operator_policies_reason_placeholder()}
              data-testid="operator-policies-reason"
              class="roomy:h-touch roomy:text-base"
            />
          </div>
          <div class="flex flex-wrap items-center gap-3">
            <Button
              type="submit"
              class="roomy:min-h-touch"
              disabled={savingPolicies}
              data-testid="operator-policies-submit"
            >
              {savingPolicies ? m.operator_working() : m.operator_policies_submit()}
            </Button>
          </div>
          {#if policyStatus}
            <p
              class="text-sm text-muted-foreground"
              role="status"
              data-testid="operator-policies-status"
            >
              {policyStatus}
            </p>
          {/if}
          {#if policyProblem}
            <p
              class="text-sm text-destructive"
              role="alert"
              data-testid="operator-policies-problem"
            >
              {policyProblem}
            </p>
          {/if}
        </form>
      </section>
    </div>
  </div>
{/if}
