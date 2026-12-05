<!--
  Metadata card and 5 statutory PIPA data-subject actions for a selected user:
  1. Personal data JSON disclosure package download
  2. Processing suspension / resumption (ConfirmDialog)
  3. Manual email verification (ConfirmDialog)
  4. Immediate erasure (EraseUserDialog requiring exact username re-entry)
  5. Emergency SSO release by organization ID (ConfirmDialog)
-->
<script lang="ts">
  import DownloadIcon from '@lucide/svelte/icons/download';
  import KeyRoundIcon from '@lucide/svelte/icons/key-round';
  import MailCheckIcon from '@lucide/svelte/icons/mail-check';
  import PauseCircleIcon from '@lucide/svelte/icons/pause-circle';
  import Trash2Icon from '@lucide/svelte/icons/trash-2';
  import { onDestroy } from 'svelte';

  import ConfirmDialog from '$lib/components/confirm/ConfirmDialog.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { OperatorUserSummary } from '$lib/state/backend.ts';
  import type { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';
  import { Badge } from '$lib/ui/badge/index.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import EraseUserDialog from './EraseUserDialog.svelte';
  import {
    downloadOperatorJson,
    formatOperatorTimestamp,
    operatorErrorMessage,
  } from './operator-export.ts';

  interface Props {
    store: OperatorAdminStore;
    user: OperatorUserSummary;
    locale: string;
    timeZone: string;
    onErased?: ((username: string) => void) | undefined;
  }

  let { store, user, locale, timeZone, onErased }: Props = $props();

  const uid = $props.id();

  const defaultSsoOrgId = $derived(user.sharedOrganizations[0]?.orgId ?? '');
  let actionReason = $state('');
  let ssoOrgId = $derived(defaultSsoOrgId);
  let workingForUserId = $state<string | undefined>(undefined);
  let statusMessage = $state('');
  let problemMessage = $state('');

  let suspendConfirmOpen = $state(false);
  let verifyConfirmOpen = $state(false);
  let eraseDialogOpen = $state(false);
  let ssoConfirmOpen = $state(false);
  const emptyEraseProblem = (_key: string): string => '';
  const eraseProblemKey = $derived(`${eraseDialogOpen ? '1' : '0'}\u0000${user.id}`);
  let eraseProblem = $derived(emptyEraseProblem(eraseProblemKey));
  let alive = true;

  onDestroy(() => {
    alive = false;
  });

  const working = $derived(workingForUserId === user.id);
  const isSuspended = $derived(
    user.processingSuspendedAt !== null && user.processingSuspendedAt !== undefined,
  );
  const isVerified = $derived(user.emailVerifiedAt !== null && user.emailVerifiedAt !== undefined);

  function requireReason(): string | undefined {
    const trimmed = actionReason.trim();
    if (trimmed === '') {
      problemMessage = m.operator_reason_required();
      statusMessage = '';
      return undefined;
    }
    problemMessage = '';
    return trimmed;
  }

  async function runAction(targetId: string, work: () => Promise<void>): Promise<void> {
    if (working) return;
    workingForUserId = targetId;
    statusMessage = '';
    problemMessage = '';
    try {
      await work();
    } catch (error) {
      if (alive && user.id === targetId) problemMessage = operatorErrorMessage(error);
    } finally {
      if (workingForUserId === targetId) workingForUserId = undefined;
    }
  }

  async function exportPackage(): Promise<void> {
    const reason = requireReason();
    if (!reason) return;
    const targetId = user.id;
    const targetUsername = user.username;
    await runAction(targetId, async () => {
      const pkg = await store.exportPersonalDataPackage(targetId, reason);
      if (!pkg) return;
      const exportedName = pkg.account.username || targetUsername;
      downloadOperatorJson(pkg, `fvoci-subject-data-${exportedName}`, timeZone, pkg.exportedAt);
      if (!alive || user.id !== targetId) return;
      actionReason = '';
      statusMessage = m.operator_action_export_done({ username: exportedName });
    });
  }

  async function confirmSuspension(): Promise<void> {
    const reason = requireReason();
    if (!reason) return;
    const targetId = user.id;
    const targetUsername = user.username;
    const nextSuspended = !isSuspended;
    await runAction(targetId, async () => {
      const result = await store.setSuspension(targetId, nextSuspended, reason);
      if (!result || !alive || user.id !== targetId) return;
      actionReason = '';
      statusMessage = nextSuspended
        ? m.operator_action_suspended_done({ username: targetUsername })
        : m.operator_action_resumed_done({ username: targetUsername });
    });
  }

  async function confirmVerifyEmail(): Promise<void> {
    const reason = requireReason();
    if (!reason) return;
    const targetId = user.id;
    const targetUsername = user.username;
    await runAction(targetId, async () => {
      const done = await store.verifyEmail(targetId, reason);
      if (!done || !alive || user.id !== targetId) return;
      actionReason = '';
      statusMessage = m.operator_action_verify_done({ username: targetUsername });
    });
  }

  async function confirmErase(): Promise<void> {
    const reason = requireReason();
    if (!reason) {
      eraseProblem = m.operator_reason_required();
      return;
    }
    const targetId = user.id;
    const targetUsername = user.username;
    eraseProblem = '';
    await runAction(targetId, async () => {
      let done: boolean;
      try {
        done = await store.eraseUser(targetId, reason);
      } catch (error) {
        if (alive && user.id === targetId) eraseProblem = operatorErrorMessage(error);
        throw error;
      }
      if (alive && user.id === targetId) eraseDialogOpen = false;
      if (!done) return;
      if (alive && user.id === targetId) {
        actionReason = '';
        statusMessage = m.operator_action_erase_done({ username: targetUsername });
      }
      onErased?.(targetUsername);
    });
  }

  async function confirmReleaseSso(): Promise<void> {
    const reason = requireReason();
    const orgId = ssoOrgId.trim();
    if (!reason) return;
    if (orgId === '') {
      problemMessage = m.operator_sso_org_required();
      return;
    }
    const targetId = user.id;
    await runAction(targetId, async () => {
      const done = await store.releaseOrgSso(orgId, reason);
      if (!done || !alive || user.id !== targetId) return;
      actionReason = '';
      statusMessage = m.operator_action_sso_done({ orgId });
    });
  }
</script>

<section
  class="grid gap-4 rounded-lg border bg-card p-5"
  aria-labelledby="{uid}-heading"
  data-testid="operator-subject-card"
>
  <div class="flex flex-wrap items-start justify-between gap-2">
    <div class="grid min-w-0 gap-0.5">
      <h3 id="{uid}-heading" class="truncate text-base font-semibold">
        {user.displayName} <span class="font-normal text-muted-foreground">@{user.username}</span>
      </h3>
      <p class="truncate text-sm text-muted-foreground">{user.email}</p>
      <p class="font-mono text-xs text-muted-foreground">{user.id}</p>
    </div>
    <div class="flex flex-wrap gap-1.5">
      {#if user.isAdmin}
        <Badge variant="default">{m.operator_badge_admin()}</Badge>
      {/if}
      {#if isSuspended}
        <Badge variant="destructive" data-testid="subject-suspended-badge">
          {m.operator_badge_suspended()}
        </Badge>
      {/if}
      <Badge variant={isVerified ? 'secondary' : 'outline'} data-testid="subject-verified-badge">
        {isVerified ? m.operator_badge_verified() : m.operator_badge_unverified()}
      </Badge>
    </div>
  </div>

  <dl class="grid gap-2 border-y py-3 text-xs sm:grid-cols-2">
    <div>
      <dt class="text-muted-foreground">{m.operator_subject_created()}</dt>
      <dd class="font-medium">
        {formatOperatorTimestamp(user.createdAt, locale, timeZone, m.operator_never())}
      </dd>
    </div>
    <div>
      <dt class="text-muted-foreground">{m.operator_subject_consents()}</dt>
      <dd class="font-medium">
        {m.operator_subject_consents_value({
          terms: user.termsVersion || m.operator_none(),
          privacy: user.privacyVersion || m.operator_none(),
        })}
      </dd>
    </div>
    {#if isSuspended}
      <div class="sm:col-span-2">
        <dt class="text-destructive">{m.operator_subject_suspended_at()}</dt>
        <dd class="font-medium">
          {formatOperatorTimestamp(
            user.processingSuspendedAt,
            locale,
            timeZone,
            m.operator_never(),
          )}
          {#if user.processingSuspendedReason}
            · {user.processingSuspendedReason}
          {/if}
        </dd>
      </div>
    {/if}
    {#if user.deletedAt !== null && user.deletedAt !== undefined}
      <div class="sm:col-span-2">
        <dt class="text-destructive">{m.operator_subject_pending_deletion()}</dt>
        <dd class="font-medium">
          {formatOperatorTimestamp(user.deleteAfter, locale, timeZone, m.operator_never())}
        </dd>
      </div>
    {/if}
  </dl>

  {#if user.sharedOrganizations.length > 0}
    <div class="grid gap-2">
      <h4 class="text-xs font-semibold text-muted-foreground uppercase">
        {m.operator_subject_shared_orgs()}
      </h4>
      <ul class="grid gap-1.5 text-xs">
        {#each user.sharedOrganizations as org (org.orgId)}
          <li class="flex flex-wrap items-center justify-between gap-2 rounded-md border px-3 py-2">
            <div class="min-w-0">
              <p class="truncate font-medium">{org.name} ({org.role})</p>
              <p class="truncate font-mono text-muted-foreground">{org.orgId}</p>
            </div>
            <Button
              type="button"
              size="sm"
              variant="outline"
              class="roomy:min-h-touch"
              onclick={() => {
                ssoOrgId = org.orgId;
              }}
            >
              {m.operator_use_org_id()}
            </Button>
          </li>
        {/each}
      </ul>
    </div>
  {/if}

  <div class="grid gap-3 border-t pt-4">
    <div class="grid gap-1.5">
      <Label for="{uid}-reason">{m.operator_action_reason_label()}</Label>
      <Input
        id="{uid}-reason"
        bind:value={actionReason}
        placeholder={m.operator_action_reason_placeholder()}
        data-testid="operator-action-reason"
        class="roomy:h-touch roomy:text-base"
      />
    </div>

    <div class="flex flex-wrap gap-2">
      <Button
        type="button"
        variant="outline"
        class="roomy:min-h-touch"
        disabled={working}
        data-testid="operator-action-export"
        onclick={() => void exportPackage()}
      >
        <DownloadIcon class="size-4" aria-hidden="true" />
        <span>{m.operator_action_export()}</span>
      </Button>

      <Button
        type="button"
        variant="outline"
        class="roomy:min-h-touch"
        disabled={working}
        data-testid="operator-action-suspension"
        onclick={() => {
          if (requireReason()) suspendConfirmOpen = true;
        }}
      >
        <PauseCircleIcon class="size-4" aria-hidden="true" />
        <span>
          {isSuspended ? m.operator_action_resume() : m.operator_action_suspend()}
        </span>
      </Button>

      <Button
        type="button"
        variant="outline"
        class="roomy:min-h-touch"
        disabled={working || isVerified}
        data-testid="operator-action-verify-email"
        onclick={() => {
          if (requireReason()) verifyConfirmOpen = true;
        }}
      >
        <MailCheckIcon class="size-4" aria-hidden="true" />
        <span>{m.operator_action_verify_email()}</span>
      </Button>

      <Button
        type="button"
        variant="destructive"
        class="roomy:min-h-touch"
        disabled={working}
        data-testid="operator-action-erase"
        onclick={() => {
          if (requireReason()) eraseDialogOpen = true;
        }}
      >
        <Trash2Icon class="size-4" aria-hidden="true" />
        <span>{m.operator_action_erase()}</span>
      </Button>
    </div>

    <div class="grid gap-2 border-t pt-3 sm:grid-cols-[1fr_auto] sm:items-end">
      <div class="grid gap-1.5">
        <Label for="{uid}-sso-org">{m.operator_sso_org_label()}</Label>
        <Input
          id="{uid}-sso-org"
          bind:value={ssoOrgId}
          placeholder={m.operator_sso_org_placeholder()}
          data-testid="operator-sso-org-id"
          class="font-mono roomy:h-touch roomy:text-base"
        />
      </div>
      <Button
        type="button"
        variant="outline"
        class="roomy:min-h-touch"
        disabled={working}
        data-testid="operator-action-release-sso"
        onclick={() => {
          if (!requireReason()) return;
          if (ssoOrgId.trim() === '') {
            problemMessage = m.operator_sso_org_required();
            return;
          }
          ssoConfirmOpen = true;
        }}
      >
        <KeyRoundIcon class="size-4" aria-hidden="true" />
        <span>{m.operator_action_release_sso()}</span>
      </Button>
    </div>

    {#if statusMessage}
      <p class="text-sm text-muted-foreground" role="status" data-testid="operator-action-status">
        {statusMessage}
      </p>
    {/if}
    {#if problemMessage}
      <p class="text-sm text-destructive" role="alert" data-testid="operator-action-problem">
        {problemMessage}
      </p>
    {/if}
  </div>
</section>

<ConfirmDialog
  bind:open={suspendConfirmOpen}
  title={isSuspended
    ? m.operator_confirm_resume_title({ username: user.username })
    : m.operator_confirm_suspend_title({ username: user.username })}
  description={isSuspended ? m.operator_confirm_resume_desc() : m.operator_confirm_suspend_desc()}
  confirmLabel={isSuspended ? m.operator_action_resume() : m.operator_action_suspend()}
  destructive={!isSuspended}
  onConfirm={() => void confirmSuspension()}
/>

<ConfirmDialog
  bind:open={verifyConfirmOpen}
  title={m.operator_confirm_verify_title({ username: user.username })}
  description={m.operator_confirm_verify_desc({ email: user.email })}
  confirmLabel={m.operator_action_verify_email()}
  onConfirm={() => void confirmVerifyEmail()}
/>

<ConfirmDialog
  bind:open={ssoConfirmOpen}
  title={m.operator_confirm_sso_title()}
  description={m.operator_confirm_sso_desc({ orgId: ssoOrgId.trim() })}
  confirmLabel={m.operator_action_release_sso()}
  destructive
  onConfirm={() => void confirmReleaseSso()}
/>

<EraseUserDialog
  bind:open={eraseDialogOpen}
  {user}
  reason={actionReason.trim()}
  {working}
  problem={eraseProblem}
  onConfirm={confirmErase}
/>
