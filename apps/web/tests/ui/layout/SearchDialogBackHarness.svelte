<script lang="ts">
  import SearchDialog from '$lib/features/search/SearchDialog.svelte';
  import { SearchSession } from '$lib/features/search/search-session.svelte.ts';

  let open = $state(false);
  let trigger = $state<HTMLButtonElement | undefined>();

  const session = new SearchSession({
    find: () => Promise.resolve([]),
  });
</script>

<button
  type="button"
  bind:this={trigger}
  data-testid="open-search-dialog"
  onclick={() => {
    open = true;
  }}
>
  Open Search
</button>
<span data-testid="search-open-state">{String(open)}</span>

<SearchDialog
  bind:open
  {session}
  containerOf={() => ''}
  hrefOf={() => '/'}
  onGo={() => {
    open = false;
  }}
  returnTo={() => trigger}
  locale="en"
/>
