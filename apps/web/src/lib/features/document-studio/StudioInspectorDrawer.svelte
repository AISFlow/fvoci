<!--
  The studio's panel beside the document (over it on a narrow screen): its
  outline and figures ("개요"), and its versions ("버전 이력").

  The outline lists the document's headings; a heading pressed takes the
  focus to it in the document. The figures count its characters, words and
  paragraphs, in figures of one width. Under them, the container the file is
  in (a link back to it, which asks first as the header's Back does) and a
  button that copies the document's text.

  The versions are the viewer's list (FileVersions.svelte): a version is
  shown in the edited one's place, to be read, downloaded, or gone back to.
  The list is the document's own, made again for each document shown; a
  version written from it is told to the document it was written to, though
  another be shown by the time it is done.
-->
<script lang="ts">
  import CopyIcon from '@lucide/svelte/icons/copy';
  import XIcon from '@lucide/svelte/icons/x';

  import FileVersions from '$lib/components/file-viewer/FileVersions.svelte';
  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import type { FileVersion } from '$lib/file-viewer/versions.svelte.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { Regional } from '$lib/logic/regional.ts';
  import { saveBlob } from '$lib/save.ts';
  import { Button } from '$lib/ui/button/index.js';

  import type { StudioDocument } from './studio-document.svelte.ts';
  import { headingsOf, statsOf, type Heading } from './studio-outline.ts';
  import type { InspectorTab } from './studio-view.ts';

  interface Props {
    doc: StudioDocument;
    tab: InspectorTab;
    regional?: Regional | undefined;
    containerTitle: string | undefined;
    containerHref: string | undefined;
    /** Goes back to the container, as the header's Back does (asked first where changes would be lost). */
    onContainer: () => void;
    onTab: (tab: InspectorTab) => void;
    onJump: (heading: Heading) => void;
    onClose: () => void;
    /** Whether the reader is asked about going back to a version (Back closes the question). */
    restoring?: boolean;
  }

  let {
    doc,
    tab,
    regional,
    containerTitle,
    containerHref,
    onContainer,
    onTab,
    onJump,
    onClose,
    restoring = $bindable(false),
  }: Props = $props();

  const uid = $props.id();
  // What is shown: an older version in the edited one's place, to be read, or what is edited.
  const blocks = $derived((doc.older ? doc.older.document : doc.document)?.blocks ?? []);
  const texts = $derived(
    doc.kind === 'text'
      ? [doc.older?.text ?? doc.text]
      : blocks.map((block, index) => (doc.older ? block.text : doc.blockText(index))),
  );
  const headings = $derived(headingsOf(doc.kind === 'text', blocks, texts));
  const stats = $derived(statsOf(doc.kind === 'text', texts));
  const extension = $derived(/\.[^./\\]+$/.exec(doc.name)?.[0] ?? '');
  let copied = $state(false);
  /** Tells the document shown now of a version written to it: the callback is bound to it. */
  const written = $derived.by(() => {
    const shown = doc;
    return () => void shown.written();
  });

  async function copyText(): Promise<void> {
    try {
      await navigator.clipboard.writeText(texts.join('\n'));
      copied = true;
    } catch {
      copied = false;
    }
  }

  const TABS: readonly { id: InspectorTab; label: () => string }[] = [
    { id: 'outline', label: m.documentStudio_outline },
    { id: 'versions', label: m.documentStudio_versions },
  ];

  /** The tabs' keys: the arrows go to the tab beside (round), Home and End to the first and last. */
  function onTabKey(event: KeyboardEvent): void {
    const at = TABS.findIndex((each) => each.id === tab);
    const step = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: TABS.length - 1 }[
      event.key
    ];
    const next = step === undefined ? undefined : TABS[(step + TABS.length) % TABS.length];
    if (!next) return;
    event.preventDefault();
    onTab(next.id);
    document.getElementById(`${uid}-${next.id}`)?.focus();
  }
</script>

<div class="flex h-full min-h-0 w-full flex-col bg-background" data-testid="studio-inspector">
  <div class="flex min-h-12 items-center gap-1 border-b px-2">
    <div
      role="tablist"
      aria-label={m.documentStudio_inspector()}
      class="flex flex-1 gap-1"
      tabindex="-1"
      onkeydown={onTabKey}
    >
      {#each TABS as each (each.id)}
        <button
          type="button"
          role="tab"
          id="{uid}-{each.id}"
          aria-selected={tab === each.id}
          tabindex={tab === each.id ? 0 : -1}
          aria-controls="{uid}-panel"
          class={[
            'min-h-8 rounded-md px-2.5 text-sm roomy:min-h-touch',
            tab === each.id
              ? 'bg-accent font-medium text-foreground'
              : 'text-muted-foreground hover:bg-accent',
          ]}
          data-testid="studio-inspector-{each.id}"
          onclick={() => {
            onTab(each.id);
          }}
        >
          {each.label()}
        </button>
      {/each}
    </div>
    <IconButton label={m.ui_close()} data-testid="studio-inspector-close" onclick={onClose}>
      <XIcon aria-hidden="true" />
    </IconButton>
  </div>

  <div
    id="{uid}-panel"
    role="tabpanel"
    aria-labelledby="{uid}-{tab}"
    class="flex min-h-0 flex-1 flex-col"
  >
    {#if tab === 'versions' && doc.list && doc.source}
      {#key doc}
        <FileVersions
          bind:asking={restoring}
          list={doc.list}
          source={doc.source}
          shown={doc.older?.version ?? doc.base}
          accept={extension}
          fileName={doc.name}
          {regional}
          onView={(version: FileVersion) => void doc.showVersion(version)}
          onDownload={(version: FileVersion) => {
            // Under the name of the document it was asked of, though another be shown by the time.
            const name = doc.name;
            void doc.source?.bytes(version.version).then((blob) => {
              if (blob) saveBlob(blob, name);
            });
          }}
          onWritten={written}
          {onClose}
        />
      {/key}
    {:else}
      <div class="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-3">
        <nav aria-label={m.documentStudio_outline()} data-testid="studio-outline">
          {#if headings.length === 0}
            <p class="text-sm text-muted-foreground">{m.documentStudio_outline_empty()}</p>
          {:else}
            <ol class="flex flex-col gap-0.5">
              {#each headings as heading (heading.at)}
                <li style:padding-inline-start="{(heading.level - 1) * 0.75}rem">
                  <button
                    type="button"
                    class="min-h-8 w-full truncate rounded-sm px-1.5 text-start text-sm hover:bg-accent roomy:min-h-touch"
                    data-testid="studio-outline-item"
                    onclick={() => {
                      onJump(heading);
                    }}
                  >
                    {heading.text || '—'}
                  </button>
                </li>
              {/each}
            </ol>
          {/if}
        </nav>
        <dl class="stats grid gap-x-3 gap-y-1 text-sm" data-testid="studio-stats">
          <dt class="text-muted-foreground">{m.documentStudio_stats_characters()}</dt>
          <dd class="text-right tabular-nums" data-testid="studio-stats-characters">
            {stats.characters}
          </dd>
          <dt class="text-muted-foreground">{m.documentStudio_stats_words()}</dt>
          <dd class="text-right tabular-nums">{stats.words}</dd>
          <dt class="text-muted-foreground">{m.documentStudio_stats_paragraphs()}</dt>
          <dd class="text-right tabular-nums" data-testid="studio-stats-paragraphs">
            {stats.paragraphs}
          </dd>
        </dl>
        {#if containerTitle !== undefined}
          <p class="text-sm">
            {#if containerHref}
              <a
                class="underline underline-offset-2"
                href={containerHref}
                data-testid="studio-container-link"
                onclick={(event) => {
                  // A press of its own (a new tab, a window) goes there as a link does.
                  const own =
                    event.button !== 0 ||
                    event.ctrlKey ||
                    event.metaKey ||
                    event.shiftKey ||
                    event.altKey;
                  if (own) return;
                  event.preventDefault();
                  onContainer();
                }}
              >
                {m.documentStudio_container({ container: containerTitle })}
              </a>
            {:else}
              {m.documentStudio_container({ container: containerTitle })}
            {/if}
          </p>
        {/if}
        <div class="flex items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            class="roomy:min-h-touch"
            data-testid="studio-copy-text"
            onclick={copyText}
          >
            <CopyIcon data-icon="inline-start" aria-hidden="true" />
            {m.documentStudio_copy_text()}
          </Button>
          <span class="text-sm text-muted-foreground" role="status">
            {copied ? m.documentStudio_copied() : ''}
          </span>
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  /* Each figure's name, and its number at the end of the line. */
  .stats {
    grid-template-columns: 1fr auto;
  }
</style>
