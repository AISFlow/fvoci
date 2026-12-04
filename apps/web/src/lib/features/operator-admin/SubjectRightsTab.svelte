<!--
  Tab 2 of `/admin`: mandatory-reason data-subject search and right-exercise panel.
-->
<script lang="ts">
  import SearchIcon from '@lucide/svelte/icons/search';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';
  import { Badge } from '$lib/ui/badge/index.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import { operatorErrorMessage } from './operator-export.ts';
  import SubjectActionPanel from './SubjectActionPanel.svelte';

  interface Props {
    store: OperatorAdminStore;
    locale: string;
    timeZone: string;
  }

  let { store, locale, timeZone }: Props = $props();

  const uid = $props.id();

  let query = $state('');
  let reason = $state('');
  let searching = $state(false);
  let searchProblem = $state('');
  let erasedNotice = $state('');

  async function submitSearch(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (searching) return;
    const trimmedQuery = query.trim();
    const trimmedReason = reason.trim();
    if (trimmedQuery === '') {
      searchProblem = m.operator_search_query_required();
      return;
    }
    if (trimmedReason === '') {
      searchProblem = m.operator_reason_required();
      return;
    }
    searching = true;
    searchProblem = '';
    erasedNotice = '';
    try {
      await store.searchUsers(trimmedQuery, trimmedReason);
    } catch (error) {
      searchProblem = operatorErrorMessage(error);
    } finally {
      searching = false;
    }
  }
</script>

<div class="grid gap-6" data-testid="operator-subjects-tab">
  <section class="grid gap-4 rounded-lg border bg-card p-5" aria-labelledby="{uid}-search-title">
    <div class="grid gap-1">
      <h2 id="{uid}-search-title" class="text-base font-semibold">{m.operator_search_title()}</h2>
      <p class="text-sm text-muted-foreground">{m.operator_search_description()}</p>
    </div>

    <form class="grid gap-3 sm:grid-cols-2" onsubmit={(event) => void submitSearch(event)}>
      <div class="grid gap-1.5">
        <Label for="{uid}-query">{m.operator_search_query_label()}</Label>
        <Input
          id="{uid}-query"
          bind:value={query}
          required
          placeholder={m.operator_search_query_placeholder()}
          data-testid="operator-search-query"
          class="roomy:h-touch roomy:text-base"
        />
      </div>
      <div class="grid gap-1.5">
        <Label for="{uid}-reason">{m.operator_reason_label()}</Label>
        <Input
          id="{uid}-reason"
          bind:value={reason}
          required
          placeholder={m.operator_search_reason_placeholder()}
          data-testid="operator-search-reason"
          class="roomy:h-touch roomy:text-base"
        />
      </div>
      <div class="flex flex-wrap items-center gap-3 sm:col-span-2">
        <Button
          type="submit"
          class="roomy:min-h-touch"
          disabled={searching}
          data-testid="operator-search-submit"
        >
          <SearchIcon class="size-4" aria-hidden="true" />
          <span>{searching ? m.operator_working() : m.operator_search_submit()}</span>
        </Button>
        {#if searchProblem}
          <p class="text-sm text-destructive" role="alert" data-testid="operator-search-problem">
            {searchProblem}
          </p>
        {/if}
      </div>
    </form>
  </section>

  {#if erasedNotice}
    <p
      class="rounded-md border bg-muted/50 px-4 py-2.5 text-sm text-foreground"
      role="status"
      data-testid="operator-erase-status"
    >
      {erasedNotice}
    </p>
  {/if}

  {#if store.searchQueried}
    <div class="grid gap-4 lg:grid-cols-[minmax(16rem,22rem)_1fr] lg:items-start">
      <section class="grid gap-2" aria-label={m.operator_search_results_label()}>
        {#if store.searchResults.length === 0}
          <p
            class="rounded-lg border p-4 text-sm text-muted-foreground"
            data-testid="operator-search-empty"
          >
            {m.operator_search_empty()}
          </p>
        {:else}
          <ul class="grid gap-2" data-testid="operator-search-results">
            {#each store.searchResults as candidate (candidate.id)}
              {@const active = candidate.id === store.selectedUserId}
              <li>
                <button
                  type="button"
                  aria-pressed={active}
                  data-testid="operator-search-result"
                  data-username={candidate.username}
                  class={[
                    'grid w-full gap-1 rounded-lg border p-3 text-left transition-colors hover:bg-accent/50',
                    active ? 'border-primary bg-accent/40' : 'bg-card',
                  ]}
                  onclick={() => {
                    store.selectedUserId = candidate.id;
                  }}
                >
                  <div class="flex flex-wrap items-center justify-between gap-1">
                    <span class="truncate text-sm font-medium">{candidate.displayName}</span>
                    <div class="flex flex-wrap gap-1">
                      {#if candidate.isAdmin}
                        <Badge variant="default">{m.operator_badge_admin()}</Badge>
                      {/if}
                      {#if candidate.processingSuspendedAt !== null && candidate.processingSuspendedAt !== undefined}
                        <Badge variant="destructive">{m.operator_badge_suspended()}</Badge>
                      {/if}
                    </div>
                  </div>
                  <span class="truncate text-xs text-muted-foreground">
                    @{candidate.username} · {candidate.email}
                  </span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      {#if store.selectedUser}
        {#key store.selectedUser.id}
          <SubjectActionPanel
            {store}
            user={store.selectedUser}
            {locale}
            {timeZone}
            onErased={(username: string) => {
              erasedNotice = m.operator_action_erase_done({ username });
            }}
          />
        {/key}
      {/if}
    </div>
  {/if}
</div>
