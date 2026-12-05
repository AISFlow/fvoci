<!--
  Embedded "Today's learning" tab panel inside `TodayHubPage.svelte`: connects
  `LearningTodayView` to `LearningTodayStore` for the active workspace without
  registering a competing `nameWindow`. A unit completed here is told to the hub
  (`onChanged`), whose tab badges count it.
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import LearningTodayView from '$lib/features/course/LearningTodayView.svelte';
  import type { LearningTodayItem } from '$lib/state/course-types.ts';
  import { LearningTodayStore } from '$lib/state/learning-today.svelte.ts';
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

  const store = $derived(new LearningTodayStore(workspace));
  const serverTimeZone = $derived(
    workspace.settings.timeZone === 'auto' ? 'UTC' : workspace.settings.timeZone,
  );

  $effect(() => {
    const current = store;
    return () => {
      current.close();
    };
  });

  $effect(() => {
    const id = workspaceId;
    const current = store;
    const _zone = workspace.settings.timeZone;
    untrack(() => {
      void current.load(id);
    });
  });

  function unitHref(item: LearningTodayItem): string {
    return router.href({ workspaceId, courseId: item.courseId, unitId: item.unitId });
  }

  function openUnit(item: LearningTodayItem): void {
    router.go({ workspaceId, courseId: item.courseId, unitId: item.unitId });
  }
</script>

<LearningTodayView
  {store}
  {workspaceId}
  timeZone={serverTimeZone}
  {unitHref}
  onOpenUnit={openUnit}
  onRefresh={() => void store.load(workspaceId)}
  {onChanged}
  embedded
/>
