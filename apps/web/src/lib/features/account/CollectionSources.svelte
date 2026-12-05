<!--
  Where the account's personal data came from (PIPA Article 20), read from the
  personal data package as the account settings open: each source, the
  organization or provider it names, since when, and what it is processed
  for; then how to have the processing stopped (Article 37).
-->
<script lang="ts">
  import { onMount } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { CollectionNotice, CollectionSource } from '$lib/state/backend.ts';
  import { Button } from '$lib/ui/button/index.js';

  import { providerHost, sourceKey } from './collection-sources.ts';

  interface Props {
    read: () => Promise<CollectionNotice>;
    locale: string;
    timeZone: string;
  }

  let { read, locale, timeZone }: Props = $props();

  let notice = $state.raw<CollectionNotice | undefined>(undefined);
  let unread = $state(false);
  let loadToken = 0;

  const whenFormatter = $derived(
    new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeZone }),
  );

  async function load(): Promise<void> {
    const token = ++loadToken;
    unread = false;
    try {
      const loaded = await read();
      if (token === loadToken) notice = loaded;
    } catch {
      if (token === loadToken) unread = true;
    }
  }

  onMount(() => {
    void load();
    return () => {
      loadToken += 1;
    };
  });

  function said(source: CollectionSource): string {
    const organization =
      source.kind === 'direct' || !source.organization
        ? m.account_privacy_source_some_organization()
        : source.organization;
    switch (source.kind) {
      case 'direct':
        return m.account_privacy_source_direct();
      case 'invitation':
        return m.account_privacy_source_invitation({ organization });
      case 'oidc':
        return m.account_privacy_source_oidc({ organization });
    }
  }

  /** What the data of a source is processed for: one purpose for each kind. */
  function purpose(source: CollectionSource): string {
    switch (source.kind) {
      case 'direct':
        return m.account_privacy_purpose_account_service();
      case 'oidc':
        return m.account_privacy_purpose_organization_sign_in();
      case 'invitation':
        return m.account_privacy_purpose_invitation_delivery();
    }
  }
</script>

<div class="grid gap-2 text-sm" data-testid="collection-sources">
  <p class="font-medium">{m.account_privacy_sources_title()}</p>
  {#if notice}
    <ul class="grid gap-2">
      {#each notice.sources as source (sourceKey(source))}
        {@const host = source.kind === 'oidc' ? providerHost(source.issuer) : undefined}
        <li class="grid gap-0.5" data-testid="collection-source" data-kind={source.kind}>
          <span>{said(source)}</span>
          <span class="text-xs text-muted-foreground">
            {m.account_privacy_source_since({ when: whenFormatter.format(source.firstAt) })}
            {#if host}
              · {m.account_privacy_source_provider({ host })}
            {/if}
          </span>
          <span class="text-xs text-muted-foreground">{purpose(source)}</span>
        </li>
      {/each}
    </ul>
    <p class="text-muted-foreground" data-testid="collection-suspend-right">
      {m.account_privacy_suspend_right()}
      {#if notice.suspensionRight.privacyUrl}
        <a
          href={notice.suspensionRight.privacyUrl}
          target="_blank"
          rel="noopener noreferrer"
          class="underline underline-offset-4 hover:text-foreground"
          data-testid="collection-privacy-link"
        >
          {m.account_privacy_suspend_policy()}<span class="sr-only"> {m.legal_new_tab()}</span>
        </a>
      {:else}
        {m.account_privacy_suspend_operator()}
      {/if}
    </p>
  {:else if unread}
    <p class="text-xs text-destructive" role="alert" data-testid="collection-sources-problem">
      {m.account_privacy_sources_failed()}
      <Button type="button" variant="link" class="h-auto p-0 text-xs" onclick={() => void load()}>
        {m.account_privacy_sources_retry()}
      </Button>
    </p>
  {:else}
    <p class="text-xs text-muted-foreground" role="status">
      {m.account_privacy_sources_loading()}
    </p>
  {/if}
</div>
