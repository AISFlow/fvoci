<!--
  The document the studio shows, under its header and banners: loading; one
  that cannot be read (StudioFailed.svelte); a text file as text
  (StudioTextEditor.svelte); a Word or Hangul document on its page
  (StudioPackageCanvas.svelte). An older version is shown in the edited
  one's place, to be read.
-->
<script lang="ts">
  import { isMarkdownName } from '$lib/file-viewer/studio.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';

  import type { StudioDocument } from './studio-document.svelte.ts';
  import StudioFailed from './StudioFailed.svelte';
  import type { PageWidth, TextMode } from './studio-view.ts';
  import StudioPackageCanvas from './StudioPackageCanvas.svelte';
  import StudioTextEditor from './StudioTextEditor.svelte';

  interface Props {
    doc: StudioDocument | undefined;
    mode: TextMode;
    width: PageWidth;
    /** The zoom, in percent. */
    zoom: number;
  }

  let { doc, mode, width, zoom }: Props = $props();
</script>

{#if !doc || doc.status.name === 'loading'}
  <p class="grid h-full place-items-center text-muted-foreground" role="status">
    {m.documentStudio_loading()}
  </p>
{:else if doc.status.name === 'failed'}
  <StudioFailed {doc} reason={doc.status.reason} />
{:else if doc.kind === 'text'}
  <StudioTextEditor
    name={doc.name}
    text={doc.older ? doc.older.text : doc.text}
    markdown={isMarkdownName(doc.name)}
    {mode}
    readOnly={!doc.canWrite || doc.older !== undefined}
    onText={(text: string) => {
      doc.setText(text);
    }}
  />
{:else}
  {@const read = doc.older?.document ?? doc.document}
  <StudioPackageCanvas
    blocks={read?.blocks ?? []}
    textOf={(index: number) =>
      doc.older ? (read?.blocks[index]?.text ?? '') : doc.blockText(index)}
    readOnly={!doc.canWrite || doc.older !== undefined}
    {width}
    {zoom}
    onText={(index: number, text: string) => {
      doc.setBlock(index, text);
    }}
  />
{/if}
