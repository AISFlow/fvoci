<!--
  Data-subject personal privacy controls inside Account Settings:
  - displays accepted Terms of Service & Privacy Policy versions and timestamps;
  - tells where the account's personal data came from and how to have its
    processing stopped (PIPA Articles 20 and 37);
  - warns clearly when PIPA Article 37 processing suspension is active;
  - downloads the PIPA Article 35 personal data JSON package safely as
    `fvoci-personal-data-YYYY-MM-DD.json`.
-->
<script lang="ts">
  import DownloadIcon from '@lucide/svelte/icons/download';
  import ShieldAlertIcon from '@lucide/svelte/icons/shield-alert';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { dateOfInstant } from '$lib/logic/dates.ts';
  import { fileName, saveBlob } from '$lib/save.ts';
  import type { CollectionNotice, PersonalDataPackage, User } from '$lib/state/backend.ts';
  import { Button } from '$lib/ui/button/index.js';

  import CollectionSources from './CollectionSources.svelte';

  interface Props {
    me: User;
    locale: string;
    timeZone: string;
    exportPersonalData: () => Promise<PersonalDataPackage>;
    /** Where the account's personal data came from, read as the section opens. */
    readCollectionNotice: () => Promise<CollectionNotice>;
    /** The section was asked for by name (the yearly notice's link): it comes into view. */
    reveal?: boolean;
  }

  let {
    me,
    locale,
    timeZone,
    exportPersonalData,
    readCollectionNotice,
    reveal = false,
  }: Props = $props();

  /** Brings the section into view where it was asked for by name. */
  function revealed(section: HTMLElement): void {
    if (reveal) section.scrollIntoView({ block: 'nearest' });
  }

  let working = $state(false);
  let exported = $state(false);
  let problem = $state('');

  const whenFormatter = $derived(
    new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short', timeZone }),
  );

  function formatTimestamp(ms: number | undefined): string {
    if (ms === undefined || !Number.isFinite(ms)) return m.account_privacy_not_recorded();
    return whenFormatter.format(ms);
  }

  async function downloadPersonalData(): Promise<void> {
    if (working) return;
    working = true;
    exported = false;
    problem = '';
    try {
      const pkg = await exportPersonalData();
      const day = dateOfInstant(pkg.exportedAt, timeZone);
      const name = fileName(`fvoci-personal-data-${day}`, '.json', 'fvoci-personal-data');
      const blob = new Blob([JSON.stringify(pkg, null, 2)], {
        type: 'application/json;charset=utf-8',
      });
      saveBlob(blob, name);
      exported = true;
    } catch {
      problem = m.account_privacy_export_failed();
    } finally {
      working = false;
    }
  }
</script>

<section {@attach revealed} class="grid gap-3 border-t pt-4" data-testid="personal-privacy-section">
  <h4 class="font-medium">{m.account_privacy_title()}</h4>

  {#if me.processingSuspendedAt !== undefined}
    <div
      class="flex items-start gap-2.5 rounded-md border border-destructive/50 bg-destructive/5 p-3 text-sm"
      role="alert"
      data-testid="processing-suspended-notice"
    >
      <ShieldAlertIcon class="mt-0.5 size-4 shrink-0 text-destructive" aria-hidden="true" />
      <div class="grid gap-1">
        <p class="font-medium text-destructive">{m.account_privacy_suspended_title()}</p>
        <p class="text-muted-foreground">
          {m.account_privacy_suspended_description({
            when: formatTimestamp(me.processingSuspendedAt),
          })}
        </p>
      </div>
    </div>
  {/if}

  <dl class="grid gap-2 text-sm" data-testid="consent-summary">
    <div class="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-0.5">
      <dt class="text-muted-foreground">{m.account_privacy_terms_label()}</dt>
      <dd class="text-right" data-testid="consent-terms-status">
        <span class="font-medium">{me.termsVersion || m.account_privacy_unversioned()}</span>
        <span class="text-xs text-muted-foreground">
          · {formatTimestamp(me.termsAcceptedAt)}
        </span>
      </dd>
    </div>
    <div class="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-0.5">
      <dt class="text-muted-foreground">{m.account_privacy_policy_label()}</dt>
      <dd class="text-right" data-testid="consent-privacy-status">
        <span class="font-medium">{me.privacyVersion || m.account_privacy_unversioned()}</span>
        <span class="text-xs text-muted-foreground">
          · {formatTimestamp(me.privacyAcceptedAt)}
        </span>
      </dd>
    </div>
  </dl>

  <CollectionSources read={readCollectionNotice} {locale} {timeZone} />

  <div class="flex flex-wrap items-center gap-2">
    <Button
      type="button"
      variant="outline"
      class="roomy:min-h-touch"
      disabled={working}
      data-testid="export-personal-data"
      onclick={() => void downloadPersonalData()}
    >
      <DownloadIcon class="size-4" aria-hidden="true" />
      <span>{working ? m.account_working() : m.account_privacy_export_button()}</span>
    </Button>
  </div>

  {#if exported}
    <p class="text-xs text-muted-foreground" role="status" data-testid="export-personal-data-done">
      {m.account_privacy_export_done()}
    </p>
  {/if}
  {#if problem}
    <p class="text-xs text-destructive" role="alert" data-testid="export-personal-data-problem">
      {problem}
    </p>
  {/if}
</section>
