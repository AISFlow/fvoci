<!--
  The variable codebook: per numeric variable the label tables print, its
  unit and its definition. Kept with the studio's state, so a dataset loaded
  again keeps what was written for the columns it still has.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Input } from '$lib/ui/input/index.js';

  import type { StudioState } from './studio.svelte.ts';

  interface Props {
    studio: StudioState;
  }

  let { studio }: Props = $props();

  const uid = $props.id();
</script>

<section class="grid min-w-0 gap-2" aria-labelledby="{uid}-title">
  <h3 id="{uid}-title" class="text-sm font-medium">{m.academic_codebook_title()}</h3>
  {#if studio.codebook.length === 0}
    <p class="text-sm text-muted-foreground">{m.academic_codebook_empty()}</p>
  {:else}
    <ul class="grid gap-3" data-testid="academic-codebook">
      {#each studio.codebook as entry (entry.variable)}
        <li class="grid gap-2 rounded-lg border border-border p-2">
          <span class="font-mono text-sm break-all">{entry.variable}</span>
          <div class="grid gap-2 sm:grid-cols-2">
            <Input
              bind:value={entry.displayLabel}
              aria-label={m.academic_codebook_label_of({ variable: entry.variable })}
              placeholder={m.academic_codebook_label()}
              class="roomy:min-h-touch"
            />
            <Input
              bind:value={entry.unit}
              aria-label={m.academic_codebook_unit_of({ variable: entry.variable })}
              placeholder={m.academic_codebook_unit()}
              class="roomy:min-h-touch"
            />
          </div>
          <Input
            bind:value={entry.definition}
            aria-label={m.academic_codebook_definition_of({ variable: entry.variable })}
            placeholder={m.academic_codebook_definition()}
            class="roomy:min-h-touch"
          />
        </li>
      {/each}
    </ul>
  {/if}
</section>
