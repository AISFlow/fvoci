<!--
  One paragraph of a Word or Hangul document on the studio's page: a field
  of its text that grows with it (studio-fit.ts), set as a heading where the
  paragraph is one. Where a finger types, its text is 16px at least, at any
  zoom: iOS Safari zooms the page into a field of smaller text as it takes
  the focus (app.css, `fine`). A paragraph is one line of text: Enter goes
  on to the next paragraph, and line breaks pasted in become spaces. A
  paragraph the studio cannot edit (studio-blocks.ts `locked`) is drawn as
  text, marked, and not focused.
-->
<script lang="ts">
  import LockIcon from '@lucide/svelte/icons/lock';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { isComposing } from '$lib/keys.ts';

  import { fitSoon, sizesItself } from './studio-fit.ts';

  interface Props {
    index: number;
    text: string;
    level: number;
    locked: boolean;
    readOnly: boolean;
    /** What the field is called: a heading, a paragraph, a cell. */
    label: string;
    onText: (text: string) => void;
  }

  let { index, text, level, locked, readOnly, label, onText }: Props = $props();

  /** Where the browser does not size the field itself: sized again whenever its text is set. */
  function fit(field: HTMLTextAreaElement): void {
    if (field.value === text) fitSoon(field);
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key !== 'Enter' || isComposing(event) || event.shiftKey) return;
    event.preventDefault();
    const fields = [
      ...document.querySelectorAll<HTMLTextAreaElement>('[data-studio-block]:not([readonly])'),
    ];
    const at = fields.indexOf(event.currentTarget as HTMLTextAreaElement);
    fields[at + 1]?.focus();
  }
</script>

{#if locked}
  <p
    id="studio-block-{index}"
    class={[
      'block-text relative py-0.5 ps-5 whitespace-pre-wrap text-muted-foreground',
      level > 0 && 'font-semibold',
    ]}
    title={m.documentStudio_locked()}
    tabindex="-1"
    data-level={level}
    data-testid="studio-block-locked"
  >
    <span class="lock" aria-hidden="true"><LockIcon class="size-3.5" /></span>
    <span class="sr-only">{m.documentStudio_locked()}</span>
    {text}
  </p>
{:else}
  <textarea
    id="studio-block-{index}"
    {@attach sizesItself ? undefined : fit}
    rows="1"
    value={text}
    readonly={readOnly}
    aria-label={label}
    spellcheck="true"
    class={[
      'block-text field block w-full resize-none overflow-hidden rounded-sm border-0 bg-transparent px-0.5 py-0.5 leading-relaxed text-foreground outline-none',
      'focus-visible:bg-accent focus-visible:ring-2 focus-visible:ring-ring',
      level > 0 && 'font-semibold',
    ]}
    data-studio-block={index}
    data-level={level}
    oninput={(event) => {
      const field = event.currentTarget;
      const flat = field.value.replace(/\r?\n/g, ' ');
      if (flat !== field.value) field.value = flat;
      onText(flat);
    }}
    {onkeydown}></textarea>
{/if}

<style>
  /* A heading's size by its level, in the studio's own chunk rather than the app's style sheet. */
  .block-text {
    --size: 1em;
    font-size: var(--size);
  }
  .block-text[data-level='1'] {
    --size: 1.75em;
  }
  .block-text[data-level='2'] {
    --size: 1.5em;
  }
  .block-text[data-level='3'] {
    --size: 1.3em;
  }
  .block-text[data-level='4'] {
    --size: 1.15em;
  }
  .block-text[data-level='5'] {
    --size: 1.05em;
  }
  /* 16px at least, at any zoom, unless the pointer is precise on a wide screen (app.css, `fine`). */
  @media not all and (pointer: fine) and (min-width: 48rem) {
    .block-text {
      font-size: max(16px, var(--size));
    }
  }
  /* The field is as tall as its text, sized by the browser; studio-fit.ts where it is not. */
  .field {
    field-sizing: content;
  }
  .lock {
    position: absolute;
    inset-inline-start: 0;
    top: 0.35em;
  }
  /* Printed, a paragraph is text: no field's focus or marks. */
  @media print {
    .field {
      background: none;
      box-shadow: none;
    }
  }
</style>
