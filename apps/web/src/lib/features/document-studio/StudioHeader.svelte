<!--
  The studio's header: back to where the file is, its name and the version
  edited, whether it is saved ("저장됨" / "편집 중" / "임시 드래프트 복구됨"),
  the panel's button, and "Save as new version" (Ctrl+S, Cmd+S on a Mac).
  Under the tabs, the tools of the document shown: the page's width and zoom
  for a Word or Hangul document, the view of a text file (edit, split, read).
-->
<script lang="ts">
  import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
  import MinusIcon from '@lucide/svelte/icons/minus';
  import PanelRightIcon from '@lucide/svelte/icons/panel-right';
  import PlusIcon from '@lucide/svelte/icons/plus';
  import SaveIcon from '@lucide/svelte/icons/save';
  import type { Snippet } from 'svelte';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { shortcutKeys, shortcutLabel } from '$lib/keys.ts';
  import { Button } from '$lib/ui/button/index.js';

  import type { StudioDocument } from './studio-document.svelte.ts';
  import type { PageWidth, TextMode } from './studio-view.ts';

  interface Props {
    doc: StudioDocument | undefined;
    backHref: string | undefined;
    onBack: () => void;
    inspectorOpen: boolean;
    onInspector: () => void;
    /** The tab bar, between the header and the tools. */
    tabs: Snippet;
    width: PageWidth;
    zoom: number;
    mode: TextMode;
    onWidth: (width: PageWidth) => void;
    onZoom: (step: -1 | 1) => void;
    onMode: (mode: TextMode) => void;
  }

  let {
    doc,
    backHref,
    onBack,
    inspectorOpen,
    onInspector,
    tabs,
    width,
    zoom,
    mode,
    onWidth,
    onZoom,
    onMode,
  }: Props = $props();

  const ready = $derived(doc?.status.name === 'ready');
  const saving = $derived(doc?.saving.name === 'saving');
  const badge = $derived(
    saving
      ? m.documentStudio_saving()
      : doc?.badge === 'restored'
        ? m.documentStudio_status_restored()
        : doc?.badge === 'editing'
          ? m.documentStudio_status_editing()
          : m.documentStudio_status_saved(),
  );
  const canSave = $derived(ready && doc?.canWrite === true && doc.dirty && !saving && !doc.older);

  const WIDTHS = [
    { id: 'a4', label: m.documentStudio_width_a4 },
    { id: 'wide', label: m.documentStudio_width_wide },
  ] as const;
  const MODES = [
    { id: 'edit', label: m.documentStudio_mode_edit },
    { id: 'split', label: m.documentStudio_mode_split },
    { id: 'read', label: m.documentStudio_mode_read },
  ] as const;

  const plainPress = (event: MouseEvent): boolean =>
    event.button === 0 && !event.ctrlKey && !event.metaKey && !event.shiftKey && !event.altKey;
</script>

{#snippet choice(selected: boolean, label: string, testid: string, onclick: () => void)}
  <button
    type="button"
    aria-pressed={selected}
    class={[
      'min-h-8 rounded-sm px-2.5 text-sm roomy:min-h-touch',
      selected
        ? 'bg-background font-medium text-foreground shadow-sm'
        : 'text-muted-foreground hover:text-foreground',
    ]}
    data-testid={testid}
    {onclick}
  >
    {label}
  </button>
{/snippet}

<header
  class="studio-chrome flex min-h-12 items-center gap-1 border-b py-1 ps-1 pe-2"
  data-testid="studio-header"
>
  <a
    href={backHref ?? '/'}
    class="grid size-9 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none roomy:size-touch"
    aria-label={m.documentStudio_back()}
    data-testid="studio-back"
    onclick={(event) => {
      if (!plainPress(event)) return;
      event.preventDefault();
      onBack();
    }}
  >
    <ArrowLeftIcon class="size-5" aria-hidden="true" />
  </a>
  <div class="flex min-w-0 flex-1 items-center gap-2">
    <h1 class="min-w-0 truncate text-base font-semibold" data-testid="studio-title">
      {doc?.name || m.documentStudio_title()}
    </h1>
    {#if ready && doc}
      <span
        class="shrink-0 rounded-sm border px-1.5 py-0.5 text-xs text-muted-foreground tabular-nums"
        data-testid="studio-version"
      >
        {m.documentStudio_version({ version: doc.base })}
      </span>
      <span
        class={[
          'shrink-0 rounded-full px-2 py-0.5 text-xs font-medium max-sm:hidden',
          doc.badge === 'saved' && !saving
            ? 'bg-muted text-muted-foreground'
            : 'bg-primary/15 text-foreground',
        ]}
        role="status"
        data-testid="studio-save-state"
        data-state={saving ? 'saving' : doc.badge}
      >
        {badge}
      </span>
    {/if}
  </div>
  <IconButton
    label={m.documentStudio_inspector()}
    aria-expanded={inspectorOpen}
    aria-pressed={inspectorOpen}
    data-testid="studio-inspector-toggle"
    onclick={onInspector}
  >
    <PanelRightIcon aria-hidden="true" />
  </IconButton>
  <Button
    class="shrink-0 roomy:min-h-touch"
    disabled={!canSave}
    title="{m.documentStudio_save()} ({shortcutLabel('S')})"
    aria-keyshortcuts={shortcutKeys('S')}
    data-testid="studio-save"
    onclick={() => void doc?.save()}
  >
    <SaveIcon data-icon="inline-start" aria-hidden="true" />
    <span class="max-sm:sr-only">{m.documentStudio_save()}</span>
  </Button>
</header>

{@render tabs()}

{#if ready && doc}
  <div
    class="studio-chrome flex flex-wrap items-center gap-2 border-b px-2 py-1"
    data-testid="studio-tools"
  >
    {#if doc.kind === 'package'}
      <div
        class="flex items-center gap-0.5 rounded-md bg-muted p-0.5"
        role="group"
        aria-label={m.documentStudio_width()}
      >
        {#each WIDTHS as each (each.id)}
          {@render choice(width === each.id, each.label(), `studio-width-${each.id}`, () => {
            onWidth(each.id);
          })}
        {/each}
      </div>
      <div
        class="flex items-center gap-0.5"
        role="group"
        aria-label={m.documentStudio_zoom({ percent: zoom })}
      >
        <IconButton
          label={m.documentStudio_zoom_out()}
          disabled={zoom <= 80}
          data-testid="studio-zoom-out"
          onclick={() => {
            onZoom(-1);
          }}
        >
          <MinusIcon aria-hidden="true" />
        </IconButton>
        <span class="w-12 text-center text-sm tabular-nums" data-testid="studio-zoom">{zoom}%</span>
        <IconButton
          label={m.documentStudio_zoom_in()}
          disabled={zoom >= 150}
          data-testid="studio-zoom-in"
          onclick={() => {
            onZoom(1);
          }}
        >
          <PlusIcon aria-hidden="true" />
        </IconButton>
      </div>
    {:else}
      <div
        class="flex items-center gap-0.5 rounded-md bg-muted p-0.5"
        role="group"
        aria-label={m.documentStudio_mode()}
      >
        {#each MODES as each (each.id)}
          {@render choice(mode === each.id, each.label(), `studio-mode-${each.id}`, () => {
            onMode(each.id);
          })}
        {/each}
      </div>
    {/if}
    <span class="ml-auto text-xs text-muted-foreground tabular-nums sm:hidden" role="status">
      {badge}
    </span>
  </div>
{/if}
