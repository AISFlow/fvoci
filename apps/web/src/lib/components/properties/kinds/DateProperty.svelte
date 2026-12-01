<!--
  The value of a date property: a day, or a moment when it carries a time,
  or a range from one to another.

  A value without a time is a calendar day, the same day for every reader.
  A value with a time is a moment; its day and its time are entered and shown
  on the clock of the reader's time zone, which comes from their account
  (`regional.timeZone`), not from the device. "Today" is the day the current
  moment falls on in that time zone.

  The picker works on a copy. Whatever closes it (Escape, pressing outside,
  the sheet's button) saves the copy, once, and only when it differs from
  the stored value. `onChange` gets the wire value that `formatDateValue`
  makes, or undefined for a cleared value.
-->
<script lang="ts">
  import { onDestroy, untrack, type Snippet } from 'svelte';

  import type { Presentation } from '$lib/components/picker-surface/presentation.ts';
  import PickerSurface from '$lib/components/picker-surface/PickerSurface.svelte';
  import type { DatePoint } from '$lib/logic/dates.ts';
  import { displayCalendarDate, displayDateTime, type DisplayContext } from '$lib/logic/format.ts';
  import type { Regional } from '$lib/logic/regional.ts';
  import { parseDateValue, type PropertyValue, type StoredDateValue } from '$lib/logic/wire.ts';

  import { DatePickerDraft } from './date-picker-draft.svelte.ts';
  import DatePropertyPicker from './DatePropertyPicker.svelte';

  interface Props {
    /** The name of the property. */
    name: string;
    /** The stored value. */
    value: PropertyValue | undefined;
    editable: boolean;
    /** Shown where there is no value; empty for nothing. */
    placeholder: string;
    locale: string;
    regional: Regional;
    /** The current moment; defaults to the clock. */
    now?: number;
    presentation?: Presentation;
    startOpen?: boolean;
    /**
     * Draws what opens the picker, in place of the value: a button of the bar
     * of a selection. `props` are spread on it, before its own attributes.
     */
    opener?: Snippet<[{ props: Record<string, unknown> }]>;
    /** Where the focus goes once the picker closes, for an `opener` not to be seen. */
    returnFocus?: () => HTMLElement | null | undefined;
    /**
     * The value stands for several cards whose values differ: none is shown
     * as chosen, and clearing is offered all the same (it clears them all).
     */
    mixed?: boolean;
    onChange?: (value: StoredDateValue | undefined) => void;
    /** More of the picker, under its switches (how a card repeats). */
    extra?: Snippet | undefined;
  }

  let {
    name,
    value,
    editable,
    placeholder,
    locale,
    regional,
    now,
    presentation = 'popover',
    startOpen = false,
    opener,
    returnFocus,
    mixed = false,
    onChange,
    extra,
  }: Props = $props();

  const zone = $derived(regional.timeZone);
  const stored = $derived(parseDateValue(value));
  const context = $derived<DisplayContext>({
    locale,
    timeZone: zone,
    hourCycle: regional.hourCycle,
    ...(now === undefined ? {} : { now }),
  });

  const picker = new DatePickerDraft(
    {
      stored: () => stored,
      zone: () => zone,
      locale: () => locale,
      now: () => now,
      mixed: () => mixed,
      onChange: () => onChange,
    },
    untrack(() => startOpen && editable),
  );

  // Removed while open (the card closed under it): keep what was picked.
  onDestroy(() => {
    picker.destroyIfPicking();
  });

  const pointText = (point: DatePoint): string =>
    point.instant === undefined
      ? displayCalendarDate(point.date, context)
      : displayDateTime(point.instant, context);

  const shown = $derived(picker.open ? picker.draft : stored);
  const text = $derived.by(() => {
    if (!shown.from) return '';
    return shown.to ? `${pointText(shown.from)} → ${pointText(shown.to)}` : pointText(shown.from);
  });
</script>

{#if editable}
  <PickerSurface
    bind:open={() => picker.open, picker.setOpen}
    {presentation}
    title={name}
    {returnFocus}
  >
    {#snippet trigger({ props }: { props: Record<string, unknown> })}
      {#if opener}
        {@render opener({ props })}
      {:else}
        <button
          {...props}
          type="button"
          data-slot="property-date"
          class="flex min-h-8 w-full min-w-0 items-center rounded-md px-2 py-1 text-left hover:bg-muted aria-expanded:bg-muted roomy:min-h-touch"
        >
          <span class="sr-only">{name}</span>
          {#if text !== ''}
            <span class="min-w-0 truncate">{text}</span>
          {:else if placeholder !== ''}
            <span data-slot="property-empty" class="text-muted-foreground">{placeholder}</span>
          {/if}
        </button>
      {/if}
    {/snippet}

    <DatePropertyPicker {picker} {name} {locale} {regional} {mixed} {extra} />
  </PickerSurface>
{:else if text !== ''}
  <span data-slot="property-date" class="block min-w-0 truncate px-2 py-1.5" title={text}>
    {text}
  </span>
{:else if placeholder !== ''}
  <span data-slot="property-empty" class="block px-2 py-1.5 text-muted-foreground">
    {placeholder}
  </span>
{/if}
