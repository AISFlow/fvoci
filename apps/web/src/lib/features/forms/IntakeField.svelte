<!--
  One question of an intake form, as whoever holds its address answers it:
  the input of its type (a line of text, a number, an address, a date, a list
  to choose one from, boxes to tick), its label, its help, and what is wrong
  with the answer. Every input is 16px, so that a phone does not zoom into it,
  and as tall as a finger.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { Answer } from '$lib/logic/intake-form.ts';
  import type { PublicFormField } from '$lib/state/board-form-types.ts';
  import { Input } from '$lib/ui/input/index.js';

  interface Props {
    field: PublicFormField;
    /** What is answered so far. */
    value: Answer | undefined;
    /** What is wrong with the answer, if anything. */
    error: string | undefined;
    onChange: (value: Answer) => void;
    /** The prefix of its elements' ids. */
    id: string;
  }

  let { field, value, error, onChange, id }: Props = $props();

  const text = $derived(typeof value === 'string' ? value : '');
  const chosen = $derived<readonly string[]>(
    typeof value === 'string' || value === undefined ? [] : value,
  );
  const described = $derived(
    [field.helpText ? `${id}-help` : '', error ? `${id}-error` : ''].filter(Boolean).join(' ') ||
      undefined,
  );

  const INPUT_TYPES = {
    text: 'text',
    number: 'text',
    url: 'url',
    email: 'email',
    phone: 'tel',
    date: 'date',
  } as const;
  const INPUT_MODES = {
    text: undefined,
    number: 'decimal',
    url: 'url',
    email: 'email',
    phone: 'tel',
    date: undefined,
  } as const;
  const AUTOCOMPLETE = {
    text: 'off',
    number: 'off',
    url: 'url',
    email: 'email',
    phone: 'tel',
    date: 'off',
  } as const;

  function toggle(optionId: string, checked: boolean): void {
    onChange(checked ? [...chosen, optionId] : chosen.filter((one) => one !== optionId));
  }
</script>

{#snippet label(forId: string | undefined)}
  <svelte:element
    this={forId ? 'label' : 'legend'}
    for={forId}
    class="text-sm font-medium"
    id={`${id}-label`}
  >
    {field.label}
    {#if field.required}
      <span class="font-normal text-muted-foreground">· {m.intake_required()}</span>
    {/if}
  </svelte:element>
{/snippet}

{#snippet foot()}
  {#if field.helpText}
    <p id={`${id}-help`} class="text-sm whitespace-pre-line text-muted-foreground">
      {field.helpText}
    </p>
  {/if}
  {#if error}
    <p id={`${id}-error`} class="text-sm text-destructive" data-testid="intake-field-error">
      {error}
    </p>
  {/if}
{/snippet}

<div class="grid gap-1.5" data-testid="intake-field" data-property={field.propertyId}>
  {#if field.type === 'select'}
    {@render label(`${id}-input`)}
    <select
      id={`${id}-input`}
      class="min-h-touch w-full min-w-0 rounded-lg border border-input-border bg-transparent px-2.5 text-base aria-invalid:border-destructive"
      value={text}
      required={field.required}
      aria-invalid={error ? 'true' : undefined}
      aria-describedby={described}
      onchange={(event) => {
        onChange(event.currentTarget.value);
      }}
    >
      <option value="">{m.intake_select_none()}</option>
      {#each field.options as option (option.id)}
        <option value={option.id}>{option.label}</option>
      {/each}
    </select>
    {@render foot()}
  {:else if field.type === 'multiSelect'}
    <fieldset class="grid gap-1" aria-describedby={described}>
      {@render label(undefined)}
      {#each field.options as option (option.id)}
        <label class="flex min-h-touch items-center gap-3 text-base">
          <input
            type="checkbox"
            class="size-5 shrink-0 accent-primary"
            checked={chosen.includes(option.id)}
            aria-invalid={error ? 'true' : undefined}
            onchange={(event) => {
              toggle(option.id, event.currentTarget.checked);
            }}
          />
          <span class="min-w-0 break-words">{option.label}</span>
        </label>
      {/each}
      {@render foot()}
    </fieldset>
  {:else if field.type === 'checkbox'}
    <label class="flex min-h-touch items-center gap-3 text-base">
      <input
        id={`${id}-input`}
        type="checkbox"
        class="size-5 shrink-0 accent-primary"
        checked={text === 'true'}
        required={field.required}
        aria-invalid={error ? 'true' : undefined}
        aria-describedby={described}
        onchange={(event) => {
          onChange(event.currentTarget.checked ? 'true' : 'false');
        }}
      />
      <span class="min-w-0 font-medium break-words">
        {field.label}
        {#if field.required}
          <span class="font-normal text-muted-foreground">· {m.intake_required()}</span>
        {/if}
      </span>
    </label>
    {@render foot()}
  {:else}
    {@render label(`${id}-input`)}
    <Input
      id={`${id}-input`}
      type={INPUT_TYPES[field.type]}
      inputmode={INPUT_MODES[field.type]}
      autocomplete={AUTOCOMPLETE[field.type]}
      class="h-auto min-h-touch text-base"
      value={text}
      maxlength={5000}
      required={field.required}
      aria-invalid={error ? 'true' : undefined}
      aria-describedby={described}
      oninput={(event: Event & { currentTarget: HTMLInputElement }) => {
        onChange(event.currentTarget.value);
      }}
    />
    {@render foot()}
  {/if}
</div>
