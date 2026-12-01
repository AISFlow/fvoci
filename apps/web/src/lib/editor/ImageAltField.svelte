<!--
  The alternative text (`alt`) of a selected image in the body editor, edited
  in the selection bubble (`SelectionBubbleBar.svelte`). Opens pre-filled with
  the image's current `alt`, tracks the opened image across remote transactions
  so deleting it never overwrites a neighbour, saves on Enter or the save button
  (an empty field clears `alt`), and cancels on Escape without closing a dialog.
-->
<script lang="ts">
  import CheckIcon from '@lucide/svelte/icons/check';
  import type { Editor } from '@tiptap/core';
  import type { Transaction } from '@tiptap/pm/state';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { isComposing } from '$lib/keys.ts';

  import { isImageTargetAt, MAX_IMAGE_ALT, selectedImageOf, setImageAltAt } from './image-alt.ts';

  interface Props {
    editor: Editor;
    ondone: () => void;
  }

  let { editor, ondone }: Props = $props();

  let draft = $state('');
  let targetPos = -1;
  let targetFileId = '';
  let targetAlive = false;

  /** Initializes, focuses, and tracks the target image's position until unmounted. */
  function opened(field: HTMLInputElement): () => void {
    const selected = selectedImageOf(editor);
    targetPos = selected?.pos ?? -1;
    targetFileId = selected?.fileId ?? '';
    targetAlive = selected !== undefined;
    const start = selected?.alt ?? '';
    draft = start;
    field.value = start;
    field.focus();
    field.select();

    const onTransaction = ({ transaction }: { transaction: Transaction }): void => {
      if (!targetAlive) return;
      if (transaction.docChanged) {
        const mapped = transaction.mapping.mapResult(targetPos);
        if (mapped.deleted || !isImageTargetAt(editor, mapped.pos, targetFileId)) {
          targetAlive = false;
          done();
          return;
        }
        targetPos = mapped.pos;
      }
      const selected = selectedImageOf(editor);
      if (selected?.pos !== targetPos || selected.fileId !== targetFileId) {
        targetAlive = false;
        ondone();
      }
    };
    editor.on('transaction', onTransaction);
    return () => {
      editor.off('transaction', onTransaction);
      if (targetAlive) {
        targetAlive = false;
        ondone();
      }
    };
  }

  function done(): void {
    targetAlive = false;
    editor.view.focus();
    ondone();
  }

  function save(): void {
    if (targetAlive) {
      setImageAltAt(editor, targetPos, targetFileId, draft);
    }
    done();
  }

  function keys(event: KeyboardEvent): void {
    if (isComposing(event)) return;
    if (event.key === 'Enter') {
      event.preventDefault();
      save();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      done();
    }
  }

  function buttonKeys(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      done();
    }
  }
</script>

<input
  class="doc-alt-field"
  type="text"
  enterkeyhint="done"
  maxlength={MAX_IMAGE_ALT}
  aria-label={m.editor_image_alt()}
  placeholder={m.editor_image_alt_placeholder()}
  data-testid="image-alt-input"
  bind:value={draft}
  onkeydown={keys}
  {@attach opened}
/>
<button
  type="button"
  data-format="alt-save"
  aria-label={m.editor_image_alt_save()}
  title={m.editor_image_alt_save()}
  onclick={save}
  onkeydown={buttonKeys}
>
  <CheckIcon aria-hidden="true" />
</button>

<style>
  .doc-alt-field {
    flex: 1 1 auto;
    min-width: 0;
    width: min(18rem, calc(100vw - 5rem));
    height: 2rem;
    padding: 0 0.5rem;
    border: 1px solid var(--input-border);
    border-radius: var(--radius-md);
    background: var(--background);
    color: var(--foreground);
    /* No smaller than this, or a phone zooms in when the field takes the focus. */
    font-size: var(--text-base);
  }
  .doc-alt-field:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 1px;
  }
  button[data-format='alt-save'] {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 2rem;
    height: 2rem;
    padding: 0 0.375rem;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: inherit;
    cursor: pointer;
  }
  button[data-format='alt-save']:hover {
    background: var(--accent);
    color: var(--accent-foreground);
  }
  button[data-format='alt-save']:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 1px;
  }
  button[data-format='alt-save'] :global(svg) {
    width: 1rem;
    height: 1rem;
  }
  @media (pointer: coarse) {
    .doc-alt-field {
      height: 2.75rem;
    }
    button[data-format='alt-save'] {
      min-width: 2.75rem;
      height: 2.75rem;
    }
  }
</style>
