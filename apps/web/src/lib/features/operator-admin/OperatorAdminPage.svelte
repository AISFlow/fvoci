<!--
  `/admin` SaaS Operator Compliance Console (PIPA).
  Lazily split behind `OperatorAdminHost.svelte` so non-administrators never
  download any operator UI code. Always shows the statutory metadata-only notice
  banner at the top and requires step-up password confirmation.
-->
<script lang="ts">
  import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
  import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
  import ShieldCheckIcon from '@lucide/svelte/icons/shield-check';
  import { untrack } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { nameWindow } from '$lib/layout/window-title.svelte.ts';
  import type { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Tabs from '$lib/ui/tabs/index.js';

  import DestructionsTab from './DestructionsTab.svelte';
  import MailSuppressionsTab from './MailSuppressionsTab.svelte';
  import OperatorStepUpGate from './OperatorStepUpGate.svelte';
  import OverviewTab from './OverviewTab.svelte';
  import RegistersTab from './RegistersTab.svelte';
  import SubjectRightsTab from './SubjectRightsTab.svelte';

  interface Props {
    store: OperatorAdminStore;
    username: string;
    hasPassword?: boolean | undefined;
    locale: string;
    timeZone: string;
    homeHref: string;
    onGoHome: () => void;
    onConfirmPassword: (password: string) => Promise<void>;
  }

  let {
    store,
    username,
    hasPassword,
    locale,
    timeZone,
    homeHref,
    onGoHome,
    onConfirmPassword,
  }: Props = $props();

  nameWindow(() => [m.operator_title()]);

  type TabId = 'overview' | 'subjects' | 'registers' | 'destructions' | 'mail';
  let activeTab = $state<TabId>('overview');

  $effect(() => {
    const ready = store.status === 'ready';
    const tab = activeTab;
    if (!ready || store.stepUpRevision < 0) return;
    untrack(() => {
      if (tab === 'registers') {
        if (!store.auditLoaded && !store.auditLoading) {
          void store.loadAudit({ reset: true }).catch(() => undefined);
        }
        if (!store.privilegesLoaded && !store.privilegeLoading) {
          void store.loadPrivileges({ reset: true }).catch(() => undefined);
        }
      } else if (tab === 'destructions') {
        if (!store.destructionsLoaded && !store.destructionLoading) {
          void store.loadDestructions({ reset: true }).catch(() => undefined);
        }
      } else if (tab === 'mail') {
        if (!store.mail.loaded && !store.mail.loading) {
          void store.mail.load({ reset: true });
        }
      }
    });
  });

  function goHome(event: MouseEvent): void {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
      return;
    }
    event.preventDefault();
    onGoHome();
  }
</script>

<main
  tabindex="-1"
  class="mx-auto flex min-h-dvh w-full max-w-5xl flex-col gap-5 px-4 py-6 outline-none"
  data-testid="operator-admin-page"
>
  <header class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex min-w-0 items-center gap-2">
      <a
        href={homeHref}
        class="inline-flex size-9 shrink-0 items-center justify-center rounded-md hover:bg-accent"
        aria-label={m.operator_back()}
        data-testid="operator-back"
        onclick={goHome}
      >
        <ArrowLeftIcon class="size-5" aria-hidden="true" />
      </a>
      <div class="min-w-0">
        <h1 class="truncate text-xl font-semibold tracking-tight">{m.operator_title()}</h1>
        <p class="truncate text-xs text-muted-foreground">{m.operator_subtitle()}</p>
      </div>
    </div>

    {#if store.status === 'ready'}
      <Button
        type="button"
        size="sm"
        variant="outline"
        class="roomy:min-h-touch"
        data-testid="operator-refresh-overview"
        onclick={() => void store.refreshOverview()}
      >
        <RefreshCwIcon class="size-3.5" aria-hidden="true" />
        <span>{m.operator_refresh()}</span>
      </Button>
    {/if}
  </header>

  <section
    class="flex items-start gap-2.5 rounded-lg border bg-muted/60 px-4 py-3 text-sm"
    aria-label={m.operator_scope_notice_label()}
    data-testid="operator-scope-notice"
  >
    <ShieldCheckIcon class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
    <p class="text-foreground">{m.operator_scope_notice()}</p>
  </section>

  {#if store.status === 'loading'}
    <p class="text-muted-foreground" role="status" data-testid="operator-loading">
      {m.operator_loading()}
    </p>
  {:else if store.status === 'stepUp'}
    <OperatorStepUpGate mode="inline" {username} {hasPassword} onConfirm={onConfirmPassword} />
  {:else if store.status === 'failed'}
    <div class="grid justify-items-start gap-3" data-testid="operator-failed">
      <p class="text-muted-foreground" role="alert">{m.operator_load_failed()}</p>
      <Button class="roomy:min-h-touch" onclick={() => void store.load()}>
        {m.operator_retry()}
      </Button>
    </div>
  {:else if store.status === 'ready'}
    <Tabs.Root bind:value={activeTab} class="grid gap-4">
      <Tabs.List
        class="flex h-auto w-full flex-wrap justify-start gap-1 group-data-horizontal/tabs:h-auto"
      >
        <Tabs.Trigger
          value="overview"
          class="h-auto flex-none px-3 py-1.5 roomy:min-h-touch"
          data-testid="operator-tab-overview"
        >
          {m.operator_tab_overview()}
        </Tabs.Trigger>
        <Tabs.Trigger
          value="subjects"
          class="h-auto flex-none px-3 py-1.5 roomy:min-h-touch"
          data-testid="operator-tab-subjects"
        >
          {m.operator_tab_subjects()}
        </Tabs.Trigger>
        <Tabs.Trigger
          value="registers"
          class="h-auto flex-none px-3 py-1.5 roomy:min-h-touch"
          data-testid="operator-tab-registers"
        >
          {m.operator_tab_registers()}
        </Tabs.Trigger>
        <Tabs.Trigger
          value="destructions"
          class="h-auto flex-none px-3 py-1.5 roomy:min-h-touch"
          data-testid="operator-tab-destructions"
        >
          {m.operator_tab_destructions()}
        </Tabs.Trigger>
        <Tabs.Trigger
          value="mail"
          class="h-auto flex-none px-3 py-1.5 roomy:min-h-touch"
          data-testid="operator-tab-mail"
        >
          {m.operator_tab_mail()}
        </Tabs.Trigger>
      </Tabs.List>

      <Tabs.Content value="overview">
        <OverviewTab {store} {locale} {timeZone} />
      </Tabs.Content>
      <Tabs.Content value="subjects">
        <SubjectRightsTab {store} {locale} {timeZone} />
      </Tabs.Content>
      <Tabs.Content value="registers">
        <RegistersTab {store} {locale} {timeZone} />
      </Tabs.Content>
      <Tabs.Content value="destructions">
        <DestructionsTab {store} {locale} {timeZone} />
      </Tabs.Content>
      <Tabs.Content value="mail">
        <MailSuppressionsTab {store} {locale} {timeZone} />
      </Tabs.Content>
    </Tabs.Root>
  {/if}
</main>

<OperatorStepUpGate
  mode="modal"
  bind:open={store.stepUpModal}
  {username}
  {hasPassword}
  onConfirm={onConfirmPassword}
/>
