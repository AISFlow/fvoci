<!--
  The variables of a descriptive table or a correlation matrix, chosen from
  the numeric columns, in the dataset's order; a correlation takes at most
  `MAX_CORRELATED` of them.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';

  import { labelOf } from './data/codebook.ts';
  import { MAX_CORRELATED, type StudioState } from './studio.svelte.ts';

  interface Props {
    studio: StudioState;
  }

  let { studio }: Props = $props();

  const full = $derived(studio.kind === 'correlation' && studio.variables.length >= MAX_CORRELATED);
</script>

<fieldset class="grid min-w-0 gap-1.5" data-testid="academic-variables">
  <legend class="mb-1 text-sm font-medium">{m.academic_table_variables()}</legend>
  <div class="flex flex-wrap gap-x-4 gap-y-1">
    {#each studio.numeric as name (name)}
      {@const on = studio.variables.includes(name)}
      <label class="flex min-w-0 items-center gap-2 text-sm roomy:min-h-touch">
        <input
          type="checkbox"
          class="size-4 shrink-0 accent-primary"
          checked={on}
          disabled={!on && full}
          onchange={(event: Event & { currentTarget: HTMLInputElement }) => {
            studio.toggleVariable(name, event.currentTarget.checked);
          }}
        />
        <span class="break-all">{labelOf(studio.codebook, name)}</span>
      </label>
    {/each}
  </div>
  {#if full}
    <p class="text-xs text-muted-foreground">
      {m.academic_table_variables_full({ count: MAX_CORRELATED })}
    </p>
  {/if}
</fieldset>
