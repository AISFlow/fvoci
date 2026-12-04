<!--
  A text file in the studio: its text in a field, beside it how it reads, or
  only how it reads ("편집" / "분할" / "읽기"). Markdown reads as a body of
  the app does: read into the app's own blocks (editor/markdown.ts) and drawn
  as a body is (BodyView.svelte), so that nothing of it is taken as markup to
  run; other text reads as itself. Split on a narrow screen, the two are one
  over the other.

  Printed, the text is there once and whole: how it reads, never the field
  (which shows only what fits in it); in "편집", where how it reads is not
  drawn, the text as it is written.
-->
<script lang="ts">
  import BodyView from '$lib/editor/BodyView.svelte';
  import { markdownToBlocks } from '$lib/editor/markdown.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';

  import type { TextMode } from './studio-view.ts';

  interface Props {
    name: string;
    text: string;
    markdown: boolean;
    mode: TextMode;
    readOnly: boolean;
    onText: (text: string) => void;
  }

  let { name, text, markdown, mode, readOnly, onText }: Props = $props();

  const preview = $derived(
    markdown && mode !== 'edit'
      ? { type: 'doc', content: markdownToBlocks(text).content }
      : undefined,
  );
</script>

<div
  class={['studio-text grid h-full min-h-0 w-full gap-3', mode === 'split' && 'split']}
  data-testid="studio-text"
  data-mode={mode}
>
  {#if mode !== 'read'}
    <textarea
      class="studio-paper pane w-full resize-none rounded-md bg-background p-4 font-mono text-base leading-relaxed text-foreground shadow-sm ring-1 ring-border outline-none focus-visible:ring-2 focus-visible:ring-ring fine:md:text-sm"
      aria-label={m.documentStudio_text_label({ name })}
      value={text}
      readonly={readOnly}
      spellcheck="true"
      data-testid="studio-text-field"
      oninput={(event) => {
        onText(event.currentTarget.value);
      }}></textarea>
  {/if}
  <section
    class={[
      'studio-paper pane reads overflow-auto rounded-md bg-background p-4 shadow-sm ring-1 ring-border',
      mode === 'edit' && 'print-only',
    ]}
    aria-label={m.documentStudio_preview()}
    data-testid="studio-text-preview"
  >
    {#if preview}
      <BodyView doc={preview} zoomImages={false} />
    {:else}
      <pre class="m-0 font-sans text-sm leading-relaxed whitespace-pre-wrap">{text}</pre>
    {/if}
  </section>
</div>

<style>
  /* Split: one above the other on a narrow screen, side by side from 48rem. */
  .split {
    grid-template-rows: 1fr 1fr;
  }
  @media (min-width: 48rem) {
    .split {
      grid-template-columns: 1fr 1fr;
      grid-template-rows: none;
    }
  }
  .pane {
    min-height: 12rem;
  }
  .print-only {
    display: none;
  }
  @media print {
    .studio-text {
      display: block;
      height: auto;
    }
    textarea {
      display: none;
    }
    .reads {
      display: block;
      overflow: visible;
      min-height: 0;
    }
  }
</style>
