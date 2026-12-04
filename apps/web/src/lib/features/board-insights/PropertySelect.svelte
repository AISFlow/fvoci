<!--
  A labelled choice of one property of the board (or of none, where `none`
  names that line): the browser's own list, 16 px on a phone so that iOS
  does not zoom into it, and a finger's height where fingers are used.
-->
<script lang="ts">
  import type { PropertyTemplate } from '$lib/logic/wire.ts';

  interface Props {
    label: string;
    properties: readonly PropertyTemplate[];
    /** The property chosen; '' for none. */
    value: string;
    onchange: (id: string) => void;
    /** The line for no property, where there may be none. */
    none?: string | undefined;
    testId: string;
  }

  let { label, properties, value, onchange, none, testId }: Props = $props();

  const uid = $props.id();
</script>

<div class="field">
  <label for="{uid}-select" class="text-sm text-muted-foreground">{label}</label>
  <select
    id="{uid}-select"
    class="h-9 w-full rounded-md border border-input-border bg-background px-3 text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 fine:md:text-sm roomy:min-h-touch"
    {value}
    data-testid={testId}
    onchange={(event) => {
      onchange(event.currentTarget.value);
    }}
  >
    {#if none !== undefined}
      <option value="">{none}</option>
    {/if}
    {#each properties as property (property.id)}
      <option value={property.id}>{property.name}</option>
    {/each}
  </select>
</div>

<style>
  .field {
    display: grid;
    gap: 0.25rem;
    min-width: 0;
    flex: 1 1 10rem;
    max-width: 18rem;
  }
</style>
