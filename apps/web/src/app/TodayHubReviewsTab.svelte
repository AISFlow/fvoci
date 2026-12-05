<!--
  Embedded "Today's reviews" tab panel inside `TodayHubPage.svelte`: connects
  `TodayReviewsView` to `TodayReviewsStore` for the active workspace without
  registering a competing `nameWindow`. A review completed here is told to the
  hub (`onChanged`), whose tab badges count it.
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import TodayReviewsView from '$lib/features/course/TodayReviewsView.svelte';
  import type { TodayReviewItem } from '$lib/state/course-types.ts';
  import { todayReviews } from '$lib/state/unit-reviews.svelte.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  import type { Router } from './router.svelte.ts';

  interface Props {
    workspace: Workspace;
    workspaceId: string;
    router: Router;
    /** Something due was completed here. */
    onChanged?: (() => void) | undefined;
  }

  let { workspace, workspaceId, router, onChanged }: Props = $props();

  const store = $derived(todayReviews(workspace));

  $effect(() => {
    const id = workspaceId;
    const current = store;
    const _zone = workspace.settings.timeZone;
    const _version = current.version;
    untrack(() => {
      void current.load(id);
    });
  });

  function unitRoute(item: TodayReviewItem) {
    return { workspaceId, courseId: item.containerId, unitId: item.unitId };
  }
</script>

<TodayReviewsView
  {store}
  {workspaceId}
  autoLoad={false}
  unitHref={(item: TodayReviewItem) => router.href(unitRoute(item))}
  onOpenUnit={(item: TodayReviewItem) => {
    router.go(unitRoute(item));
  }}
  {onChanged}
  embedded
/>
