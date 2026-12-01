<!--
  Compact slot at the top of a course's left column for learner progress and
  study-schedule summary; hidden when empty.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    progress?: Snippet | undefined;
  }

  let { progress }: Props = $props();
</script>

{#if progress}
  <div
    class="flex shrink-0 flex-col gap-2 border-b px-3 py-2.5 empty:hidden"
    data-testid="course-header"
  >
    {@render progress()}
  </div>
{/if}
