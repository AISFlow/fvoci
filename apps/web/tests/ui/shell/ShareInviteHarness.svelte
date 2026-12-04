<!--
  The share dialog inside a shell, as far as the people's opener goes: what it
  opens is said beside it (`harness-people-open`), and whether it is itself open
  (`harness-share-open`). The shell can also close it and open it again, as a
  change from elsewhere would (`harness-close-share`, `harness-open-share`).
-->
<script lang="ts">
  import type { ComponentProps } from 'svelte';

  import { providePeopleOpener } from '$lib/features/shell/people-opener.svelte.ts';
  import ShareDialog from '$lib/features/shell/ShareDialog.svelte';

  let props: Omit<ComponentProps<typeof ShareDialog>, 'open'> = $props();
  const people = providePeopleOpener();
  let open = $state(true);
</script>

<ShareDialog bind:open {...props} />
<p data-testid="harness-people-open">{String(people.open)}</p>
<p data-testid="harness-share-open">{String(open)}</p>
<button type="button" data-testid="harness-close-share" onclick={() => (open = false)}>
  close
</button>
<button type="button" data-testid="harness-open-share" onclick={() => (open = true)}>open</button>
