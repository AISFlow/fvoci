<!--
  What every card an intake form takes gets unasked: values of the board's
  properties set on it whatever the answers (`defaults`, which win over an
  answer under the same property), and an option of a select property drawn at
  random by the server for each card (`assignment`): any of the options chosen,
  or one drawn the fewest times so far. A draw is of a select that has options,
  and from one of them at least: the last one chosen stays chosen.
-->
<script lang="ts">
  import Trash2Icon from '@lucide/svelte/icons/trash-2';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { isAskedType } from '$lib/logic/intake-form.ts';
  import type { PropertyTemplate } from '$lib/logic/wire.ts';
  import type { AssignmentStrategy, RandomAssignment } from '$lib/state/board-form-types.ts';
  import { Input } from '$lib/ui/input/index.js';
  import { Switch } from '$lib/ui/switch/index.js';

  import { localDay } from './form-settings.ts';

  interface Props {
    defaults: Record<string, unknown>;
    assignment: RandomAssignment | undefined;
    properties: readonly PropertyTemplate[];
    /** The properties the form asks for: it neither sets nor draws them. */
    asked: ReadonlySet<string>;
  }

  let { defaults = $bindable(), assignment = $bindable(), properties, asked }: Props = $props();
  const uid = $props.id();

  const byId = $derived(new Map(properties.map((property) => [property.id, property])));
  // A property is asked, set unasked, or drawn: one of the three at most.
  const settable = $derived(
    properties.filter(
      (property) =>
        isAskedType(property.type) &&
        !asked.has(property.id) &&
        !(property.id in defaults) &&
        property.id !== assignment?.propertyId,
    ),
  );
  const selects = $derived(
    properties.filter(
      (property) =>
        property.type === 'select' &&
        property.options.length > 0 &&
        !asked.has(property.id) &&
        !(property.id in defaults),
    ),
  );
  const drawnFrom = $derived(assignment ? byId.get(assignment.propertyId) : undefined);

  /** The value a property starts with when it is set unasked. */
  function startingValue(property: PropertyTemplate): unknown {
    switch (property.type) {
      case 'select':
        return property.options[0]?.id ?? '';
      case 'multiSelect':
        return [];
      case 'checkbox':
        return 'true';
      case 'date':
        return { from: localDay() };
      default:
        return '';
    }
  }

  function set(propertyId: string, value: unknown): void {
    defaults = { ...defaults, [propertyId]: value };
  }

  function unset(propertyId: string): void {
    defaults = Object.fromEntries(Object.entries(defaults).filter(([id]) => id !== propertyId));
  }

  function draw(on: boolean): void {
    const first = selects[0];
    assignment =
      on && first
        ? {
            propertyId: first.id,
            optionIds: first.options.map((one) => one.id),
            strategy: 'uniform',
          }
        : undefined;
  }

  function drawFrom(propertyId: string): void {
    const property = byId.get(propertyId);
    if (!assignment || !property) return;
    assignment = { ...assignment, propertyId, optionIds: property.options.map((one) => one.id) };
  }

  function toggleOption(optionId: string, on: boolean): void {
    if (!assignment || (!on && assignment.optionIds.length <= 1)) return;
    const optionIds = on
      ? [...assignment.optionIds, optionId]
      : assignment.optionIds.filter((one) => one !== optionId);
    assignment = { ...assignment, optionIds };
  }

  /** The options of a multi-select value. */
  const chosenOf = (value: unknown): string[] =>
    Array.isArray(value) ? value.filter((one): one is string => typeof one === 'string') : [];

  const dateOf = (value: unknown): string =>
    typeof value === 'object' && value !== null && 'from' in value && typeof value.from === 'string'
      ? value.from
      : '';

  const SELECT_CLASS =
    'border-input-border min-h-touch w-full min-w-0 rounded-lg border bg-transparent px-2.5 text-base fine:md:text-sm';
</script>

{#snippet valueInput(property: PropertyTemplate, value: unknown)}
  {#if property.type === 'select'}
    <select
      class={SELECT_CLASS}
      aria-label={property.name}
      value={typeof value === 'string' ? value : ''}
      onchange={(event) => {
        set(property.id, event.currentTarget.value);
      }}
    >
      {#each property.options as option (option.id)}
        <option value={option.id}>{option.label}</option>
      {/each}
    </select>
  {:else if property.type === 'multiSelect'}
    {@const chosen = chosenOf(value)}
    <div class="flex flex-wrap gap-x-4">
      {#each property.options as option (option.id)}
        <label class="flex min-h-touch items-center gap-2 text-sm">
          <input
            type="checkbox"
            class="size-4 accent-primary"
            checked={chosen.includes(option.id)}
            onchange={(event) => {
              set(
                property.id,
                event.currentTarget.checked
                  ? [...chosen, option.id]
                  : chosen.filter((one) => one !== option.id),
              );
            }}
          />
          {option.label}
        </label>
      {/each}
    </div>
  {:else if property.type === 'checkbox'}
    <Switch
      aria-label={property.name}
      checked={value === 'true'}
      onCheckedChange={(on: boolean) => {
        set(property.id, on ? 'true' : 'false');
      }}
    />
  {:else}
    <Input
      class="roomy:min-h-touch"
      aria-label={property.name}
      type={property.type === 'date' ? 'date' : 'text'}
      value={property.type === 'date' ? dateOf(value) : typeof value === 'string' ? value : ''}
      oninput={(event: Event & { currentTarget: HTMLInputElement }) => {
        const text = event.currentTarget.value;
        set(property.id, property.type === 'date' ? (text ? { from: text } : null) : text);
      }}
    />
  {/if}
{/snippet}

<section class="grid gap-3" aria-labelledby={`${uid}-defaults`}>
  <h3 id={`${uid}-defaults`} class="text-sm font-semibold">{m.boardform_defaults()}</h3>
  {#each Object.entries(defaults) as [propertyId, value] (propertyId)}
    {@const property = byId.get(propertyId)}
    {#if property}
      <div class="grid gap-1" data-testid="form-default">
        <div class="flex items-center gap-2">
          <span class="min-w-0 flex-1 truncate text-sm font-medium">{property.name}</span>
          <IconButton
            label={m.boardform_remove_default()}
            onclick={() => {
              unset(propertyId);
            }}
          >
            <Trash2Icon aria-hidden="true" />
          </IconButton>
        </div>
        {@render valueInput(property, value)}
      </div>
    {/if}
  {/each}
  {#if settable.length > 0}
    <label class="grid gap-1 text-sm">
      {m.boardform_add_default()}
      <select
        class={SELECT_CLASS}
        value=""
        data-testid="form-add-default"
        onchange={(event) => {
          const property = byId.get(event.currentTarget.value);
          if (property) set(property.id, startingValue(property));
          event.currentTarget.value = '';
        }}
      >
        <option value="">{m.boardform_pick_property()}</option>
        {#each settable as property (property.id)}
          <option value={property.id}>{property.name}</option>
        {/each}
      </select>
    </label>
  {/if}
</section>

{#if selects.length > 0 || assignment}
  <section class="grid gap-3" aria-labelledby={`${uid}-assign`}>
    <div class="flex min-h-touch items-center justify-between gap-3">
      <h3 id={`${uid}-assign`} class="text-sm font-semibold">{m.boardform_assign()}</h3>
      <Switch
        aria-labelledby={`${uid}-assign`}
        checked={assignment !== undefined}
        data-testid="form-assign"
        onCheckedChange={draw}
      />
    </div>
    {#if assignment}
      <label class="grid gap-1 text-sm">
        {m.boardform_assign_property()}
        <select
          class={SELECT_CLASS}
          value={assignment.propertyId}
          onchange={(event) => {
            drawFrom(event.currentTarget.value);
          }}
        >
          {#each selects as property (property.id)}
            <option value={property.id}>{property.name}</option>
          {/each}
        </select>
      </label>
      {#if drawnFrom}
        <fieldset class="grid gap-1">
          <legend class="text-sm">{m.boardform_assign_options()}</legend>
          <div class="flex flex-wrap gap-x-4">
            {#each drawnFrom.options as option (option.id)}
              {@const chosen = assignment.optionIds.includes(option.id)}
              <label class="flex min-h-touch items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  class="size-4 accent-primary"
                  checked={chosen}
                  disabled={chosen && assignment.optionIds.length === 1}
                  onchange={(event) => {
                    toggleOption(option.id, event.currentTarget.checked);
                  }}
                />
                {option.label}
              </label>
            {/each}
          </div>
        </fieldset>
      {/if}
      <select
        class={SELECT_CLASS}
        aria-label={m.boardform_assign()}
        value={assignment.strategy}
        onchange={(event) => {
          const strategy: AssignmentStrategy =
            event.currentTarget.value === 'balanced' ? 'balanced' : 'uniform';
          if (assignment) assignment = { ...assignment, strategy };
        }}
      >
        <option value="uniform">{m.boardform_assign_uniform()}</option>
        <option value="balanced">{m.boardform_assign_balanced()}</option>
      </select>
    {/if}
  </section>
{/if}
