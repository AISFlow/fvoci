<!--
  What an import did, shown in place of the form when the server changed or
  left out something of the rows as it made the cards: a value that did not
  fit its property's type, a title cut short, an option past a property's
  limit. The preview could not know these; the reader is told before the
  dialog closes. "Done" takes the focus as the form goes.
-->
<script lang="ts">
  import type { Attachment } from 'svelte/attachments';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { SpreadsheetWarning } from '$lib/state/spreadsheet-import-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';

  import { warningLine } from './spreadsheet-mapping.ts';

  interface Props {
    count: number;
    warnings: readonly SpreadsheetWarning[];
    onDone: () => void;
  }

  let { count, warnings, onDone }: Props = $props();

  /** The most notes listed; the rest are counted. */
  const MOST = 20;
  const shown = $derived(warnings.slice(0, MOST));
  const more = $derived(warnings.length - shown.length);

  const focused: Attachment<HTMLElement> = (element) => {
    element.focus();
  };
</script>

<div class="grid min-w-0 gap-4" data-testid="import-spreadsheet-result">
  <Dialog.Header>
    <Dialog.Title>{m.board_import_done_title()}</Dialog.Title>
    <Dialog.Description data-testid="import-spreadsheet-result-count">
      {m.board_import_done_count({ count })}
    </Dialog.Description>
  </Dialog.Header>
  <div class="grid min-w-0 gap-1">
    <h3 class="text-sm font-medium">{m.board_import_done_notes()}</h3>
    <ul
      class="grid max-h-64 min-w-0 list-disc gap-0.5 overflow-y-auto ps-5 text-sm break-words text-muted-foreground"
      data-testid="import-spreadsheet-result-warnings"
    >
      {#each shown as warning, at (at)}
        <li>{warningLine(warning)}</li>
      {/each}
    </ul>
    {#if more > 0}
      <p class="text-sm text-muted-foreground">{m.board_import_done_more({ count: more })}</p>
    {/if}
  </div>
  <Dialog.Footer>
    <Button
      type="button"
      class="roomy:min-h-touch"
      data-testid="import-spreadsheet-done"
      {@attach focused}
      onclick={onDone}
    >
      {m.ui_done()}
    </Button>
  </Dialog.Footer>
</div>
