<!--
  The documents open in the studio, as tabs across its top: the one shown
  marked, each with its name (a dot where it has changes not saved) and a
  button that closes it. A tab is a link to its document's address (the one
  shown `aria-current`), so that a press with a modifier opens it as the
  browser does; a plain press shows it here. "Open document" lists the
  documents of the shown one's container the studio edits
  (StudioOpenPicker.svelte). The keys to the tabs are in studio-keys.ts.
-->
<script lang="ts">
  import FileTextIcon from '@lucide/svelte/icons/file-text';
  import PlusIcon from '@lucide/svelte/icons/plus';
  import XIcon from '@lucide/svelte/icons/x';

  import { m } from '$lib/i18n/paraglide/messages.js';

  import { closeKeyLabel, tabKeyLabel } from './studio-keys.ts';
  import { sameTab, type StudioTab } from './studio-tabs.ts';

  interface Props {
    tabs: readonly StudioTab[];
    active: StudioTab;
    /** A tab's name, once read; its file's identifier until then. */
    nameOf: (tab: StudioTab) => string;
    /** Whether a tab's document has changes not saved. */
    dirtyOf: (tab: StudioTab) => boolean;
    hrefOf: (tab: StudioTab) => string;
    onPick: (tab: StudioTab) => void;
    onClose: (tab: StudioTab) => void;
    onOpenPicker: () => void;
  }

  let { tabs, active, nameOf, dirtyOf, hrefOf, onPick, onClose, onOpenPicker }: Props = $props();

  const plainPress = (event: MouseEvent): boolean =>
    event.button === 0 && !event.ctrlKey && !event.metaKey && !event.shiftKey && !event.altKey;
</script>

<div
  class="studio-chrome flex min-h-10 items-stretch gap-1 border-b bg-muted/40 px-2"
  data-testid="studio-tab-bar"
>
  <nav
    aria-label={m.documentStudio_tabs()}
    class="flex min-w-0 flex-1 items-stretch gap-1 overflow-x-auto overscroll-x-contain"
  >
    {#each tabs as tab, index (`${tab.containerId}/${tab.fileId}`)}
      {@const selected = sameTab(tab, active)}
      {@const name = nameOf(tab)}
      {@const dirty = dirtyOf(tab)}
      <div
        class={[
          'tab group flex max-w-60 min-w-0 shrink-0 items-center text-sm',
          selected ? 'border-border bg-background' : 'border-transparent text-muted-foreground',
        ]}
        data-testid="studio-tab"
        data-selected={selected}
        data-dirty={dirty}
      >
        <a
          href={hrefOf(tab)}
          aria-current={selected ? 'page' : undefined}
          aria-label={dirty ? m.documentStudio_tab_unsaved({ name }) : name}
          title={index < 9 ? `${name} (${tabKeyLabel(index)})` : name}
          class="flex min-h-8 min-w-0 items-center gap-1.5 truncate py-1 pr-1 pl-2.5 outline-none focus-visible:ring-2 focus-visible:ring-ring roomy:min-h-touch"
          onclick={(event) => {
            if (!plainPress(event)) return;
            event.preventDefault();
            onPick(tab);
          }}
        >
          <FileTextIcon class="size-4 shrink-0" aria-hidden="true" />
          <span class="truncate">{name}</span>
          {#if dirty}
            <span class="size-2 shrink-0 rounded-full bg-primary" aria-hidden="true"></span>
          {/if}
        </a>
        <button
          type="button"
          class="mr-1 grid size-7 shrink-0 place-items-center rounded-sm text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none roomy:size-touch"
          aria-label={m.documentStudio_tab_close({ name })}
          title={selected
            ? `${m.documentStudio_tab_close({ name })} (${closeKeyLabel()})`
            : undefined}
          data-testid="studio-tab-close"
          onclick={() => {
            onClose(tab);
          }}
        >
          <XIcon class="size-3.5" aria-hidden="true" />
        </button>
      </div>
    {/each}
  </nav>
  <button
    type="button"
    class="my-1 inline-flex min-h-8 shrink-0 items-center gap-1 rounded-md px-2 text-sm text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none roomy:min-h-touch"
    data-testid="studio-open"
    onclick={onOpenPicker}
  >
    <PlusIcon class="size-4" aria-hidden="true" />
    <span class="max-sm:sr-only">{m.documentStudio_open()}</span>
  </button>
</div>

<style>
  /* A tab is drawn and rounded at its top and sides only, standing on the bar's line. */
  .tab {
    border-style: solid;
    border-width: 1px 1px 0;
    border-start-start-radius: var(--radius-md);
    border-start-end-radius: var(--radius-md);
  }
</style>
