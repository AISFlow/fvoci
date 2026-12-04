<!--
  The button that sends a form. While the form's request is under way
  (`working`) it turns a spinner beside its words, says it is busy, and takes
  no second press: one request at a time, whatever the form does with a
  second submit. It grows to the touch target in the roomy density.
-->
<script lang="ts">
  import LoaderCircleIcon from '@lucide/svelte/icons/loader-circle';
  import type { Snippet } from 'svelte';

  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    /** The form's request is under way. */
    working: boolean;
    /** Off for another reason than a request under way. */
    disabled?: boolean | undefined;
    variant?: 'default' | 'outline' | 'secondary' | 'destructive';
    class?: string | undefined;
    testId?: string | undefined;
    /** The id of the form it sends, where it stands outside it. */
    form?: string | undefined;
    children: Snippet;
  }

  let {
    working,
    disabled = false,
    variant = 'default',
    class: className,
    testId,
    form,
    children,
  }: Props = $props();
</script>

<Button
  type="submit"
  {variant}
  {form}
  disabled={working || disabled}
  aria-busy={working ? 'true' : undefined}
  data-testid={testId}
  class={['roomy:min-h-touch', className]}
>
  {#if working}
    <LoaderCircleIcon class="animate-spin motion-reduce:animate-none" aria-hidden="true" />
  {/if}
  {@render children()}
</Button>
