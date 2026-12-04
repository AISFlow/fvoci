<!--
  Where the studios a body's `/` opens are drawn, for a page that draws
  bodies (`BodyStudios`): each fetched only when it first opens.
-->
<script lang="ts">
  import AcademicStudioHost from '$lib/features/academic/AcademicStudioHost.svelte';
  import FilingCompareHost from '$lib/features/filing-compare/FilingCompareHost.svelte';

  import type { BodyStudios } from './body-studios.ts';

  interface Props {
    studios: BodyStudios;
  }

  let { studios }: Props = $props();
</script>

<AcademicStudioHost opener={studios.academic} />
<FilingCompareHost opener={studios.filing} />
