<!--
  One item read from a decision letter, to correct before it becomes a card:
  its code (given by its place among its source's items), its title, who
  asked and how heavy it is, the comment as written (folded), and joining it
  to the item above, splitting it in two or leaving it out. The sources and
  severities are named as the board's options are.
-->
<script lang="ts">
  import ArrowUpToLineIcon from '@lucide/svelte/icons/arrow-up-to-line';
  import ScissorsIcon from '@lucide/svelte/icons/scissors';
  import XIcon from '@lucide/svelte/icons/x';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import {
    RNR_SEVERITIES,
    RNR_SOURCES,
    SEVERITY_LABELS,
    SOURCE_LABELS,
    type RnrSeverity,
    type RnrSource,
  } from '$lib/logic/rnr-schema.ts';
  import { Input } from '$lib/ui/input/index.js';

  import { FIELD } from './fields.ts';
  import { splitPoint, type ItemPatch, type RnrItem } from './model.ts';

  interface Props {
    item: RnrItem;
    /** The item above is of the same source: the two can be one. */
    canMerge: boolean;
    /** Nothing of it changes: the items are being added to the board. */
    disabled?: boolean;
    onChange: (patch: ItemPatch) => void;
    onMerge: () => void;
    onSplit: () => void;
    onDrop: () => void;
  }

  let { item, canMerge, disabled = false, onChange, onMerge, onSplit, onDrop }: Props = $props();

  const uid = $props.id();
  const code = $derived(item.code);
</script>

<li class="grid min-w-0 gap-2 rounded-lg border p-3" data-testid="rnr-item" data-code={code}>
  <div class="flex min-w-0 items-center gap-2">
    <span class="min-w-0 flex-1 truncate font-mono text-sm font-medium" data-testid="rnr-item-code">
      {code}
    </span>
    {#if canMerge}
      <IconButton label={m.rnr_item_merge({ code })} {disabled} onclick={onMerge}>
        <ArrowUpToLineIcon />
      </IconButton>
    {/if}
    {#if splitPoint(item.comment) !== undefined}
      <IconButton label={m.rnr_item_split({ code })} {disabled} onclick={onSplit}>
        <ScissorsIcon />
      </IconButton>
    {/if}
    <IconButton label={m.rnr_item_drop({ code })} {disabled} onclick={onDrop}>
      <XIcon />
    </IconButton>
  </div>
  <Input
    value={item.title}
    aria-label={m.rnr_item_title({ code })}
    maxlength={255}
    autocomplete="off"
    {disabled}
    class="text-base roomy:h-touch"
    data-testid="rnr-item-title"
    onchange={(event: Event & { currentTarget: HTMLInputElement }) => {
      onChange({ title: event.currentTarget.value });
    }}
  />
  <div class="grid gap-2 sm:grid-cols-2">
    <select
      id="{uid}-source"
      class={FIELD}
      aria-label={m.rnr_item_source({ code })}
      value={item.source}
      {disabled}
      data-testid="rnr-item-source"
      onchange={(event) => {
        onChange({ source: event.currentTarget.value as RnrSource });
      }}
    >
      {#each RNR_SOURCES as source (source)}
        <option value={source}>{SOURCE_LABELS[source]}</option>
      {/each}
    </select>
    <select
      id="{uid}-severity"
      class={FIELD}
      aria-label={m.rnr_item_severity({ code })}
      value={item.severity}
      {disabled}
      data-testid="rnr-item-severity"
      onchange={(event) => {
        onChange({ severity: event.currentTarget.value as RnrSeverity });
      }}
    >
      {#each RNR_SEVERITIES as severity (severity)}
        <option value={severity}>{SEVERITY_LABELS[severity]}</option>
      {/each}
    </select>
  </div>
  <details class="min-w-0 text-sm">
    <summary class="cursor-pointer text-muted-foreground roomy:min-h-touch">
      {m.rnr_item_comment()}
    </summary>
    <p class="mt-1 break-words whitespace-pre-wrap" data-testid="rnr-item-comment">
      {item.comment}
    </p>
  </details>
</li>
