<!--
  The table as it will print: the caption, three rules (over the header,
  under it, under the body) and nothing else, the stars raised, the notes
  below. It scrolls sideways inside its box on a narrow screen; the page
  never does.
-->
<script lang="ts">
  import type { AcademicTable } from './table/model.ts';

  interface Props {
    table: AcademicTable;
  }

  let { table }: Props = $props();

  const ALIGN = { left: 'text-left', center: 'text-center', right: 'text-right' } as const;
</script>

<figure class="grid min-w-0 gap-2" data-testid="academic-preview">
  <figcaption class="text-sm font-semibold">{table.caption}</figcaption>
  <div class="max-w-full overflow-x-auto overscroll-x-contain">
    <table class="w-max min-w-full border-collapse text-sm tabular-nums">
      <thead>
        {#each table.head as row, rowIndex (rowIndex)}
          <tr>
            {#each row as value, column (column)}
              <th
                scope="col"
                class={[
                  'px-2 py-1 font-medium whitespace-nowrap',
                  ALIGN[table.align[column] ?? 'left'],
                ]}
              >
                {value.text}{#if value.stars}<sup>{value.stars}</sup>{/if}
              </th>
            {/each}
          </tr>
        {/each}
      </thead>
      <tbody>
        {#each table.body as row, rowIndex (rowIndex)}
          <tr>
            {#each row as value, column (column)}
              <td class={['px-2 py-0.5 whitespace-nowrap', ALIGN[table.align[column] ?? 'left']]}>
                {value.text}{#if value.stars}<sup>{value.stars}</sup>{/if}
              </td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  {#each table.notes as note, index (index)}
    <p class="text-xs text-muted-foreground">{note}</p>
  {/each}
</figure>

<style>
  /* The three rules (scoped, so the boot stylesheet gains nothing): thick over and under, thin below the header. */
  table {
    border-block: 2px solid var(--foreground);
  }

  thead {
    border-block-end: 1px solid var(--foreground);
  }
</style>
