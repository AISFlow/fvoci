<!--
  The account's hub of today (`/today`), across the spaces open: a 3-tab
  switcher (`All`, `Today's learning`, `Today's reviews`) when courses are
  available in the active workspace, plus the unified feed of diaries, due
  cards, due units, reviews, and meetings.
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';

  import { spaceName } from '$lib/features/shell/space-names.ts';
  import TodayCards from '$lib/features/today/TodayCards.svelte';
  import TodayDiaries from '$lib/features/today/TodayDiaries.svelte';
  import TodayUnits from '$lib/features/today/TodayUnits.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { nameWindow } from '$lib/layout/window-title.svelte.ts';
  import { displayDateTime } from '$lib/logic/format.ts';
  import {
    organizationNames,
    TodayHubStore,
    type TodayCardItem,
    type TodayDiary,
    type TodayUnitEntry,
    type TodayWorkspaceMeta,
    type Workspace,
  } from '$lib/state/index.ts';
  import { Button } from '$lib/ui/button/index.js';

  import { goToPlace } from './places.ts';
  import type { Router } from './router.svelte.ts';
  import TodayHubLearningTab from './TodayHubLearningTab.svelte';
  import TodayHubReviewsTab from './TodayHubReviewsTab.svelte';
  import { askToWriteToday } from './write-today.ts';

  type TodayTab = 'all' | 'learning' | 'reviews';

  interface Props {
    workspace: Workspace;
    router: Router;
  }

  let { workspace, router }: Props = $props();

  const uid = $props.id();
  const store = $derived(new TodayHubStore(workspace));

  const workspaceId = $derived(
    workspace.backend.course && workspace.info?.id && workspace.me?.id
      ? workspace.info.id
      : undefined,
  );
  const activeTab = $derived<TodayTab>(
    !workspaceId
      ? 'all'
      : router.route.kind === 'learningToday'
        ? 'learning'
        : router.route.kind === 'reviewsToday'
          ? 'reviews'
          : 'all',
  );
  nameWindow(() =>
    activeTab === 'learning'
      ? [m.learning_today_title(), m.today_hub_title()]
      : activeTab === 'reviews'
        ? [m.today_reviews_title(), m.today_hub_title()]
        : [m.today_hub_title()],
  );

  const tabs = $derived<readonly { id: TodayTab; label: string }[]>([
    { id: 'all', label: m.time_filter_all() },
    { id: 'learning', label: m.learning_today_title() },
    { id: 'reviews', label: m.today_reviews_title() },
  ]);

  function selectTab(next: TodayTab, options?: { replace?: boolean }): void {
    if (next === activeTab || !workspaceId) return;
    if (next === 'learning') {
      router.go({ workspaceId, learningToday: true }, options);
    } else if (next === 'reviews') {
      router.go({ workspaceId, reviewsToday: true }, options);
    } else {
      router.go({ todayHub: true }, options);
    }
  }

  function onTabKeydown(event: KeyboardEvent): void {
    const order = tabs.map((tab) => tab.id);
    const index = order.indexOf(activeTab);
    if (index === -1) return;
    const moves: Partial<Record<string, number>> = {
      ArrowRight: (index + 1) % order.length,
      ArrowLeft: (index - 1 + order.length) % order.length,
      Home: 0,
      End: order.length - 1,
    };
    const at = moves[event.key];
    const next = at === undefined ? undefined : order[at];
    if (!next) return;
    event.preventDefault();
    selectTab(next, { replace: true });
    const parent = (event.currentTarget as HTMLElement | null)?.parentElement;
    parent?.querySelector<HTMLButtonElement>(`[data-testid="today-tab-${next}"]`)?.focus();
  }

  $effect(() => {
    const current = store;
    return () => {
      current.close();
    };
  });

  let previousTab: TodayTab = untrack(() => activeTab);
  let previousStore: TodayHubStore | undefined;
  $effect(() => {
    const tab = activeTab;
    const current = store;
    untrack(() => {
      if (current === previousStore && tab === 'all' && previousTab !== 'all') {
        void current.load({ diaries: false });
      }
      previousStore = current;
      previousTab = tab;
    });
  });

  $effect(() => {
    const current = store;
    // Read anew in another time zone, whose today may be another day.
    const _zone = workspace.settings.timeZone;
    untrack(() => {
      void current.load();
    });
  });

  const data = $derived(store.data);
  const isEmpty = $derived(
    data?.cards.length === 0 &&
      data.units.length === 0 &&
      data.reviews.length === 0 &&
      data.meetings.length === 0 &&
      store.diaries.every((diary) => diary.writtenToday),
  );

  const orgNames = $derived(organizationNames(workspace));
  /** The space of an item, named as the switcher names it; one not listed by the name it came with. */
  function spaceOf(item: { workspace: TodayWorkspaceMeta }): string {
    const meta = item.workspace;
    if (meta.isPersonal) return m.own_space_name();
    const info = workspace.workspaces.find((one) => one.id === meta.workspaceId);
    if (!info) return meta.workspaceName || m.shell_workspace_unnamed();
    const orgName = (orgId: string | undefined) =>
      orgNames.of(orgId) || (orgId === meta.orgId ? meta.orgName : '');
    return spaceName(info, workspace.workspaces, orgName, m.shell_workspace_unnamed);
  }

  function openCard(item: TodayCardItem): void {
    goToPlace(router, {
      kind: 'card',
      id: item.cardId,
      containerId: item.boardId,
      workspaceId: item.workspace.workspaceId,
    });
  }

  function openDiary(diary: TodayDiary, write: boolean): void {
    if (write) askToWriteToday(diary.diaryId);
    router.go({ workspaceId: diary.workspaceId, diaryId: diary.diaryId });
  }

  function openUnit(targetWorkspaceId: string, containerId: string, unitId: string): void {
    goToPlace(router, { kind: 'unit', id: unitId, containerId, workspaceId: targetWorkspaceId });
  }
</script>

<div
  class="h-full overflow-y-auto overscroll-contain p-4 @columns/pane:p-6"
  data-testid="today-hub-page"
>
  <div class="mx-auto grid max-w-4xl gap-5">
    {#if workspaceId}
      <div
        role="tablist"
        aria-label={m.today_hub_title()}
        class="inline-flex justify-self-start rounded-lg border bg-muted/50 p-0.5"
        data-testid="today-hub-tabs"
      >
        {#each tabs as tab (tab.id)}
          {@const selected = activeTab === tab.id}
          <button
            type="button"
            role="tab"
            id="{uid}-tab-{tab.id}"
            aria-selected={selected}
            aria-controls="{uid}-panel-{tab.id}"
            tabindex={selected ? 0 : -1}
            data-testid="today-tab-{tab.id}"
            class={[
              'min-h-8 rounded-md px-3 text-sm font-medium transition-colors roomy:min-h-touch',
              selected
                ? 'bg-background text-foreground shadow-xs'
                : 'text-muted-foreground hover:text-foreground',
            ]}
            onclick={() => {
              selectTab(tab.id);
            }}
            onkeydown={onTabKeydown}
          >
            {tab.label}
          </button>
        {/each}
      </div>
    {/if}

    {#if activeTab === 'learning' && workspaceId}
      <div role="tabpanel" id="{uid}-panel-learning" aria-labelledby="{uid}-tab-learning">
        <TodayHubLearningTab {workspace} {workspaceId} {router} />
      </div>
    {:else if activeTab === 'reviews' && workspaceId}
      <div role="tabpanel" id="{uid}-panel-reviews" aria-labelledby="{uid}-tab-reviews">
        <TodayHubReviewsTab {workspace} {workspaceId} {router} />
      </div>
    {:else}
      <div
        role={workspaceId ? 'tabpanel' : undefined}
        id={workspaceId ? `${uid}-panel-all` : undefined}
        aria-labelledby={workspaceId ? `${uid}-tab-all` : undefined}
        class="grid gap-5"
      >
        <div class="flex flex-wrap items-center justify-between gap-3">
          <p class="text-sm text-muted-foreground">{m.today_hub_subtitle()}</p>
          <Button
            variant="outline"
            size="sm"
            class="shrink-0 roomy:min-h-touch"
            disabled={store.status === 'loading'}
            onclick={() => void store.load()}
            data-testid="today-hub-refresh"
          >
            <RefreshCwIcon class="size-4" aria-hidden="true" />
            {m.learning_today_refresh()}
          </Button>
        </div>

        {#if data && data.lockedWorkspaceCount > 0}
          <p
            class="rounded-md border bg-muted/60 px-3 py-2 text-sm text-muted-foreground"
            data-testid="today-hub-locked"
          >
            {m.today_hub_locked_notice({ count: data.lockedWorkspaceCount })}
          </p>
        {/if}

        {#if store.diaries.length > 0}
          <TodayDiaries
            diaries={store.diaries}
            onWrite={(diary: TodayDiary) => {
              openDiary(diary, true);
            }}
            onOpen={(diary: TodayDiary) => {
              openDiary(diary, false);
            }}
          />
        {/if}

        {#if store.status === 'loading' && !data}
          <p class="py-8 text-center text-muted-foreground" role="status">{m.app_loading()}</p>
        {:else if store.status === 'failed' && !data}
          <p class="py-8 text-center text-muted-foreground" role="alert">{m.app_problem_load()}</p>
        {:else if isEmpty}
          <p class="py-8 text-center text-muted-foreground" data-testid="today-hub-empty">
            {m.today_hub_empty()}
          </p>
        {:else if data}
          <TodayCards {store} {spaceOf} onOpen={openCard} />
          <TodayUnits
            {store}
            {spaceOf}
            onOpen={(unit: TodayUnitEntry) => {
              openUnit(unit.workspace.workspaceId, unit.courseId, unit.unitId);
            }}
          />

          {#if data.reviews.length > 0}
            <section class="grid gap-2" data-testid="today-hub-reviews">
              <h3 class="text-sm font-semibold text-muted-foreground">{m.today_hub_reviews()}</h3>
              <ul class="grid gap-1.5">
                {#each data.reviews as review (review.id)}
                  <li>
                    <button
                      type="button"
                      class="flex w-full flex-col items-start gap-0.5 rounded-md border px-3 py-2 text-left hover:bg-accent/50 sm:flex-row sm:items-center sm:justify-between sm:gap-3 roomy:min-h-touch"
                      onclick={() => {
                        openUnit(review.workspace.workspaceId, review.containerId, review.unitId);
                      }}
                    >
                      <span class="w-full truncate font-medium sm:w-auto sm:min-w-0 sm:flex-1">
                        {review.unitTitle || m.course_unit_untitled()}
                      </span>
                      <span class="max-w-full truncate text-xs text-muted-foreground sm:shrink-0">
                        {spaceOf(review)} · {review.courseTitle || m.course_untitled()} · {review.scheduledDate}
                      </span>
                    </button>
                  </li>
                {/each}
              </ul>
            </section>
          {/if}

          {#if data.meetings.length > 0}
            <section class="grid gap-2" data-testid="today-hub-meetings">
              <h3 class="text-sm font-semibold text-muted-foreground">{m.today_hub_meetings()}</h3>
              <ul class="grid gap-1.5">
                {#each data.meetings as meeting (meeting.meetingId)}
                  <li>
                    <button
                      type="button"
                      class="flex w-full flex-col items-start gap-0.5 rounded-md border px-3 py-2 text-left hover:bg-accent/50 sm:flex-row sm:items-center sm:justify-between sm:gap-3 roomy:min-h-touch"
                      onclick={() => {
                        goToPlace(router, {
                          kind: 'meeting',
                          id: meeting.meetingId,
                          containerId: meeting.containerId,
                          workspaceId: meeting.workspace.workspaceId,
                        });
                      }}
                    >
                      <span class="w-full truncate font-medium sm:w-auto sm:min-w-0 sm:flex-1">
                        {meeting.title}
                      </span>
                      <span class="max-w-full truncate text-xs text-muted-foreground sm:shrink-0">
                        {spaceOf(meeting)} · {displayDateTime(meeting.startsAt, {
                          locale: workspace.locale,
                          timeZone: workspace.regional.timeZone,
                          hourCycle: workspace.regional.hourCycle,
                        })}
                      </span>
                    </button>
                  </li>
                {/each}
              </ul>
            </section>
          {/if}
        {/if}
      </div>
    {/if}
  </div>
</div>
