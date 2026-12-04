<!--
  In-app keyboard shortcuts cheat sheet, lazily loaded via `ShortcutsDialog.svelte`.
  Centered modal on desktop/medium panes and full-screen sheet on compact viewports
  (390px), honoring `closeOnBack` history cleanup and accessible focus trapping.
-->
<script lang="ts">
  import XIcon from '@lucide/svelte/icons/x';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import { page } from '$lib/layout/room.svelte.ts';
  import * as Dialog from '$lib/ui/dialog/index.js';

  import { shortcutCategories } from './shortcuts-data.ts';

  interface Props {
    open: boolean;
    platform?: string | undefined;
  }

  let { open = $bindable(), platform }: Props = $props();

  const uid = $props.id();
  const compact = $derived(page.stage === 'compact');
  const categories = $derived(shortcutCategories(platform));

  closeOnBack(
    () => open,
    () => {
      open = false;
    },
  );
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    data-testid="shortcuts-dialog"
    data-shortcuts-dialog
    data-frame={compact ? 'full' : 'dialog'}
    showCloseButton={false}
    class={[
      'flex flex-col gap-0 p-0',
      compact
        ? 'top-0 left-0 h-dvh max-w-none translate-x-0 translate-y-0 rounded-none pt-(--safe-top) pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) ring-0 sm:max-w-none'
        : 'left-[calc(50%+(var(--safe-left)-var(--safe-right))/2)] max-h-[calc(100dvh-2rem-var(--safe-top)-var(--safe-bottom)-var(--keyboard))] w-[min(46rem,calc(100%-2rem-var(--safe-left)-var(--safe-right)))] max-w-none sm:max-w-none',
    ]}
  >
    <Dialog.Header class="shrink-0 flex-row items-start gap-2 border-b py-2 pr-2 pl-4">
      <div class="min-w-0 flex-1 py-1">
        <Dialog.Title class="pr-0 text-base font-semibold">{m.shortcuts_title()}</Dialog.Title>
        <Dialog.Description class="text-muted-foreground">
          {m.shortcuts_description()}
        </Dialog.Description>
      </div>
      <Dialog.Close>
        {#snippet child({ props }: { props: Record<string, unknown> })}
          <IconButton {...props} label={m.ui_close()} data-testid="close-shortcuts">
            <XIcon />
          </IconButton>
        {/snippet}
      </Dialog.Close>
    </Dialog.Header>

    <div
      class="grid min-h-0 flex-1 content-start gap-6 overflow-y-auto overscroll-contain p-4 sm:grid-cols-2"
    >
      {#each categories as category (category.id)}
        <section
          class="grid content-start gap-2.5"
          aria-labelledby="{uid}-cat-{category.id}"
          data-testid="shortcuts-category-{category.id}"
        >
          <h3
            id="{uid}-cat-{category.id}"
            class="text-xs font-semibold tracking-wide text-muted-foreground uppercase"
          >
            {category.title}
          </h3>
          <dl class="grid gap-1.5">
            {#each category.items as item (item.id)}
              <div
                class="flex items-baseline justify-between gap-3 rounded-md py-1 text-sm"
                data-shortcut={item.id}
              >
                <dt class="min-w-0 flex-1 text-foreground">{item.label}</dt>
                <dd class="flex shrink-0 flex-wrap items-center justify-end gap-1">
                  {#each item.chords as chord, chordIndex (chord.join('+'))}
                    {#if chordIndex > 0}
                      <span class="px-0.5 text-xs text-muted-foreground" aria-hidden="true">/</span>
                      <span class="sr-only">{m.shortcuts_key_or()}</span>
                    {/if}
                    <span class="inline-flex items-center gap-0.5">
                      {#each chord as key (key)}
                        <kbd
                          class="inline-flex min-w-5 items-center justify-center rounded border bg-muted/60 px-1.5 py-0.5 font-sans text-xs font-medium text-foreground shadow-2xs"
                        >
                          {key}
                        </kbd>
                      {/each}
                    </span>
                  {/each}
                </dd>
              </div>
            {/each}
          </dl>
        </section>
      {/each}
    </div>
  </Dialog.Content>
</Dialog.Root>
