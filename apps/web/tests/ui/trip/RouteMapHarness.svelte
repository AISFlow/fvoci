<!--
  The route map where the page can fold it away (`harness-fold`) or withdraw
  the map service's picture (`harness-withdraw`) at any moment, as a change
  from elsewhere (another tab of the trip, a new reading of it) would.
-->
<script lang="ts">
  import type { ComponentProps } from 'svelte';

  import TripRouteMap from '$lib/features/trip/TripRouteMap.svelte';

  let props: ComponentProps<typeof TripRouteMap> = $props();
  let folded = $state(false);
  let withdrawn = $state(false);
</script>

{#if !folded}
  <TripRouteMap {...props} picture={withdrawn ? undefined : props.picture} />
{/if}
<button type="button" data-testid="harness-fold" onclick={() => (folded = true)}>fold</button>
<button type="button" data-testid="harness-withdraw" onclick={() => (withdrawn = true)}>
  withdraw
</button>
