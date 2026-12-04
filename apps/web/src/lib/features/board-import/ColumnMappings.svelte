<!--
  What each column of a sheet becomes: the cards' title or body, one of the
  board's properties (adding to a board), a new property of a type and a
  name, or nothing. One line a column; on a narrow screen its choices stack
  under its header.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { PropertyTemplate } from '$lib/logic/wire.ts';
  import type { ImportableType } from '$lib/state/spreadsheet-import-types.ts';
  import { Input } from '$lib/ui/input/index.js';

  import {
    fillableProperties,
    importableTypeName,
    NEW_PROPERTY_TYPES,
    type ColumnChoice,
    type ColumnRow,
    type ImportMode,
  } from './spreadsheet-mapping.ts';

  interface Props {
    rows: ColumnRow[];
    mode: ImportMode;
    properties: readonly PropertyTemplate[];
    disabled: boolean;
    onchange: () => void;
  }

  let { rows = $bindable(), mode, properties, disabled, onchange }: Props = $props();

  const uid = $props.id();
  const fillable = $derived(mode === 'append' ? fillableProperties(properties) : []);

  const SELECT =
    'h-9 w-full min-w-0 rounded-md border border-input bg-background px-2 text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 md:text-sm roomy:min-h-touch';

  /** The rows with `index`'s changed: a new array, so that whoever holds them sees it. */
  function change(
    index: number,
    patch: Partial<Pick<ColumnRow, 'choice' | 'type' | 'name'>>,
  ): void {
    rows = rows.map((row) => (row.index === index ? { ...row, ...patch } : row));
    onchange();
  }
</script>

<fieldset class="grid min-w-0 gap-2" data-testid="import-spreadsheet-columns">
  <legend class="mb-1 text-sm font-medium">{m.board_import_columns()}</legend>
  {#each rows as row (row.index)}
    <div
      class="grid min-w-0 gap-1.5 rounded-md border border-border p-2 sm:grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)] sm:items-center"
      data-column={row.index}
    >
      <span class="truncate text-sm font-medium" title={row.header}>{row.header}</span>
      <div class="grid min-w-0 gap-1.5">
        <select
          id="{uid}-target-{row.index}"
          class={SELECT}
          aria-label={m.board_import_column_target({ header: row.header })}
          value={row.choice}
          {disabled}
          data-testid="import-spreadsheet-column-{row.index}"
          onchange={(event: Event) => {
            change(row.index, {
              choice: (event.currentTarget as HTMLSelectElement).value as ColumnChoice,
            });
          }}
        >
          <option value="title">{m.board_import_target_title()}</option>
          <option value="body">{m.board_import_target_body()}</option>
          <option value="new">{m.board_import_target_new()}</option>
          {#if fillable.length > 0}
            <optgroup label={m.board_import_existing_group()}>
              {#each fillable as property (property.id)}
                <option value="property:{property.id}">{property.name}</option>
              {/each}
            </optgroup>
          {/if}
          <option value="skip">{m.board_import_target_skip()}</option>
        </select>
        {#if row.choice === 'new'}
          <div class="grid min-w-0 grid-cols-2 gap-1.5">
            <select
              class={SELECT}
              aria-label={m.board_import_new_type({ header: row.header })}
              value={row.type}
              {disabled}
              data-testid="import-spreadsheet-type-{row.index}"
              onchange={(event: Event) => {
                change(row.index, {
                  type: (event.currentTarget as HTMLSelectElement).value as ImportableType,
                });
              }}
            >
              {#each NEW_PROPERTY_TYPES as type (type)}
                <option value={type}>{importableTypeName(type)}</option>
              {/each}
            </select>
            <Input
              type="text"
              aria-label={m.board_import_new_name({ header: row.header })}
              value={row.name}
              oninput={(event: Event) => {
                change(row.index, { name: (event.currentTarget as HTMLInputElement).value });
              }}
              maxlength={200}
              {disabled}
              class="roomy:min-h-touch"
              data-testid="import-spreadsheet-name-{row.index}"
            />
          </div>
        {/if}
      </div>
    </div>
  {/each}
</fieldset>
