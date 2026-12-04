<!--
  The first rows of a sheet as read, how many rows it has, and what was read
  otherwise than it is written. The table scrolls sideways inside its own
  box: a wide sheet never widens the dialog.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { SpreadsheetPreview } from '$lib/state/spreadsheet-import-types.ts';

  import { shownRows, warningLine } from './spreadsheet-mapping.ts';

  interface Props {
    preview: SpreadsheetPreview;
  }

  let { preview }: Props = $props();

  const uid = $props.id();
  const rows = $derived(shownRows(preview));
  /** The first notes; the server lists at most a hundred. */
  const warnings = $derived(preview.warnings.slice(0, 5));
</script>

<section class="grid min-w-0 gap-2" aria-labelledby="{uid}-heading">
  <div class="flex items-baseline justify-between gap-2">
    <h3 id="{uid}-heading" class="text-sm font-medium">{m.board_import_preview()}</h3>
    <p class="text-sm text-muted-foreground" data-testid="import-spreadsheet-total">
      {m.board_import_total({ count: preview.totalRows })}
    </p>
  </div>
  <div class="max-w-full overflow-x-auto rounded-md border border-border">
    <table class="w-max min-w-full text-left text-sm" data-testid="import-spreadsheet-preview">
      <thead class="bg-muted text-muted-foreground">
        <tr>
          {#each preview.headers as header, index (index)}
            <th scope="col" class="max-w-48 truncate px-2 py-1.5 font-medium">{header}</th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each rows as row, at (at)}
          <tr class="border-t border-border">
            {#each row as cell, index (index)}
              <td class="max-w-48 truncate px-2 py-1.5" title={cell}>{cell}</td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  {#if warnings.length > 0}
    <div class="grid gap-1" data-testid="import-spreadsheet-warnings">
      <h4 class="text-sm font-medium">{m.board_import_warnings()}</h4>
      <ul class="grid list-disc gap-0.5 ps-5 text-sm text-muted-foreground">
        {#each warnings as warning, at (at)}
          <li>{warningLine(warning)}</li>
        {/each}
      </ul>
    </div>
  {/if}
</section>
