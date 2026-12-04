<!--
  A button that copies `text` and says that it did, the same way wherever
  something is copied: its copy icon turns to a check and its words to
  "Copied" for two seconds, and a live region beside it says "Copied" to a
  screen reader. The region is in the page from the start, as one that is
  made with its words is often not read; out of the layout, and hidden while
  empty, as the page's other live regions are, so that it is no second status
  of the part it is in.

  The clipboard is written within the press (no `await` before it), or WebKit
  takes the request for one no person made. What was copied is the caller's to
  keep (`onCopied`, each time): the two seconds are only what the button shows.
  Where the browser lets no page write the clipboard (`onFailed`), the caller
  says so its own way; the text is still on the page to be selected.
-->
<script lang="ts">
  import { onDestroy } from 'svelte';

  import CheckIcon from '@lucide/svelte/icons/check';
  import CopyIcon from '@lucide/svelte/icons/copy';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    /** What is copied, read at the press. */
    text: string;
    /** What the button does: its words, or its name alone where it is an icon (`iconOnly`). */
    label: string;
    /** The icon alone, named `label` for a screen reader and by its tooltip. */
    iconOnly?: boolean;
    variant?: 'default' | 'outline' | 'secondary' | 'ghost';
    size?: 'default' | 'sm';
    disabled?: boolean | undefined;
    class?: string | undefined;
    testId?: string | undefined;
    /** It was copied (each time). */
    onCopied?: (() => void) | undefined;
    /** The browser let nothing write the clipboard. */
    onFailed?: (() => void) | undefined;
  }

  let {
    text,
    label,
    iconOnly = false,
    variant = 'outline',
    size,
    disabled,
    class: className,
    testId,
    onCopied,
    onFailed,
  }: Props = $props();

  /** How long the button says "Copied", in milliseconds. */
  const SHOWN_FOR = 2000;

  /** The button says "Copied" now. */
  let shown = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const name = $derived(shown ? m.ui_copied() : label);

  function copy(): void {
    let writing: Promise<void>;
    try {
      writing = navigator.clipboard.writeText(text);
    } catch {
      // No clipboard at all (an insecure page): nothing was asked of it.
      writing = Promise.reject(new Error('no clipboard'));
    }
    writing.then(
      () => {
        clearTimeout(timer);
        shown = true;
        timer = setTimeout(() => {
          shown = false;
        }, SHOWN_FOR);
        onCopied?.();
      },
      () => {
        clearTimeout(timer);
        shown = false;
        onFailed?.();
      },
    );
  }

  // Gone before the two seconds are up: nothing is left to turn back.
  onDestroy(() => {
    clearTimeout(timer);
  });
</script>

<Button
  {variant}
  size={size ?? (iconOnly ? 'icon' : 'default')}
  {disabled}
  aria-label={iconOnly ? name : undefined}
  title={iconOnly ? name : undefined}
  data-testid={testId}
  data-copied={shown ? '' : undefined}
  class={[iconOnly ? 'roomy:size-touch' : 'roomy:min-h-touch', className]}
  onclick={copy}
>
  {#if shown}
    <CheckIcon aria-hidden="true" />
  {:else}
    <CopyIcon aria-hidden="true" />
  {/if}
  {#if !iconOnly}{name}{/if}
</Button>
<span class="sr-only empty:hidden" role="status">{shown ? m.ui_copied() : ''}</span>
