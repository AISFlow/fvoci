<!--
  The questions of an intake form, as its board's admin sets them: which of
  the board's properties it asks for, in which order, under which label and
  help, whether an answer is required, and the earlier select or checkbox
  answer a question waits for before it is shown. Moving a question above the
  one it waits for takes its condition away (`movedField`).
-->
<script lang="ts">
  import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
  import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
  import Trash2Icon from '@lucide/svelte/icons/trash-2';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import {
    conditionCandidates,
    FORM_FIELDS_MAX,
    isAskedType,
    movedField,
  } from '$lib/logic/intake-form.ts';
  import type { PropertyTemplate, PropertyType } from '$lib/logic/wire.ts';
  import type { FieldCondition, FormField } from '$lib/state/board-form-types.ts';
  import { Input } from '$lib/ui/input/index.js';
  import { Switch } from '$lib/ui/switch/index.js';

  interface Props {
    fields: FormField[];
    /** The board's properties. */
    properties: readonly PropertyTemplate[];
    /** The properties the form sets unasked or draws: no question asks for them. */
    reserved: ReadonlySet<string>;
  }

  let { fields = $bindable(), properties, reserved }: Props = $props();
  const uid = $props.id();

  const byId = $derived(new Map(properties.map((property) => [property.id, property])));
  const asked = $derived(properties.filter((property) => isAskedType(property.type)));
  const unused = $derived(
    asked.filter(
      (property) =>
        !reserved.has(property.id) && !fields.some((field) => field.propertyId === property.id),
    ),
  );

  /** A question as far as conditions go: its property's type. */
  const typed = $derived(
    fields.map((field) => ({
      ...field,
      type: byId.get(field.propertyId)?.type ?? ('text' satisfies PropertyType),
    })),
  );

  interface Choice {
    readonly label: string;
    readonly condition: FieldCondition;
  }

  /** The answers a question at `index` may wait for, each a choice of the picker. */
  function choicesAt(index: number): Choice[] {
    const choices: Choice[] = [];
    for (const earlier of conditionCandidates(typed, index)) {
      const property = byId.get(earlier.propertyId);
      if (!property) continue;
      const label = earlier.label || property.name;
      if (property.type === 'checkbox') {
        for (const [equalsOptionId, text] of [
          ['true', m.boardform_checked({ label })],
          ['false', m.boardform_unchecked({ label })],
        ] as const) {
          choices.push({ label: text, condition: { propertyId: property.id, equalsOptionId } });
        }
        continue;
      }
      for (const option of property.options) {
        choices.push({
          label: m.boardform_is({ label, option: option.label }),
          condition: { propertyId: property.id, equalsOptionId: option.id },
        });
      }
    }
    return choices;
  }

  function chosenAt(index: number, choices: readonly Choice[]): string {
    const condition = fields[index]?.showWhen;
    if (!condition) return '';
    const at = choices.findIndex(
      (choice) =>
        choice.condition.propertyId === condition.propertyId &&
        choice.condition.equalsOptionId === condition.equalsOptionId,
    );
    return at < 0 ? '' : String(at);
  }

  function add(propertyId: string): void {
    if (!propertyId || fields.length >= FORM_FIELDS_MAX) return;
    fields = [...fields, { propertyId, label: '', helpText: '', required: false }];
  }

  function change(index: number, patch: Partial<FormField>): void {
    fields = fields.map((field, at) => (at === index ? { ...field, ...patch } : field));
  }

  function move(from: number, to: number): void {
    if (to < 0 || to >= fields.length) return;
    fields = movedField(typed, from, to).map(({ type: _type, ...field }) => field);
  }

  function remove(index: number): void {
    const gone = fields[index]?.propertyId;
    fields = fields
      .filter((_, at) => at !== index)
      .map((field) =>
        field.showWhen?.propertyId === gone ? { ...field, showWhen: undefined } : field,
      );
  }

  const SELECT_CLASS =
    'border-input-border min-h-touch w-full min-w-0 rounded-lg border bg-transparent px-2.5 text-base fine:md:text-sm';
</script>

<section class="grid gap-3" aria-labelledby={`${uid}-heading`}>
  <h3 id={`${uid}-heading`} class="text-sm font-semibold">{m.boardform_questions()}</h3>
  {#if asked.length === 0}
    <p class="text-sm text-muted-foreground">{m.boardform_no_properties()}</p>
  {/if}
  <ol class="grid gap-3">
    {#each fields as field, index (field.propertyId)}
      {@const property = byId.get(field.propertyId)}
      {@const choices = choicesAt(index)}
      <li class="grid gap-2 rounded-lg border p-3" data-testid="form-question">
        <div class="flex items-center gap-1">
          <span class="min-w-0 flex-1 truncate text-sm font-medium">
            {property?.name ?? field.propertyId}
          </span>
          <IconButton
            label={m.boardform_move_up()}
            disabled={index === 0}
            onclick={() => {
              move(index, index - 1);
            }}
          >
            <ArrowUpIcon aria-hidden="true" />
          </IconButton>
          <IconButton
            label={m.boardform_move_down()}
            disabled={index === fields.length - 1}
            onclick={() => {
              move(index, index + 1);
            }}
          >
            <ArrowDownIcon aria-hidden="true" />
          </IconButton>
          <IconButton
            label={m.boardform_remove_question()}
            onclick={() => {
              remove(index);
            }}
          >
            <Trash2Icon aria-hidden="true" />
          </IconButton>
        </div>
        <label class="grid gap-1 text-sm">
          {m.boardform_question_label()}
          <Input
            class="roomy:min-h-touch"
            value={field.label}
            placeholder={property?.name}
            maxlength={200}
            oninput={(event: Event & { currentTarget: HTMLInputElement }) => {
              change(index, { label: event.currentTarget.value });
            }}
          />
        </label>
        <label class="grid gap-1 text-sm">
          {m.boardform_question_help()}
          <Input
            class="roomy:min-h-touch"
            value={field.helpText}
            maxlength={1000}
            oninput={(event: Event & { currentTarget: HTMLInputElement }) => {
              change(index, { helpText: event.currentTarget.value });
            }}
          />
        </label>
        <label class="flex min-h-touch items-center justify-between gap-3 text-sm">
          {m.boardform_question_required()}
          <Switch
            checked={field.required}
            data-testid="form-question-required"
            onCheckedChange={(required: boolean) => {
              change(index, { required });
            }}
          />
        </label>
        {#if choices.length > 0}
          <label class="grid gap-1 text-sm">
            {m.boardform_show_when()}
            <select
              class={SELECT_CLASS}
              value={chosenAt(index, choices)}
              data-testid="form-question-show-when"
              onchange={(event) => {
                const at = event.currentTarget.value;
                change(index, { showWhen: at === '' ? undefined : choices[Number(at)]?.condition });
              }}
            >
              <option value="">{m.boardform_show_always()}</option>
              {#each choices as choice, at (`${choice.condition.propertyId}:${choice.condition.equalsOptionId}`)}
                <option value={String(at)}>{choice.label}</option>
              {/each}
            </select>
          </label>
        {/if}
      </li>
    {/each}
  </ol>
  {#if unused.length > 0 && fields.length < FORM_FIELDS_MAX}
    <label class="grid gap-1 text-sm">
      {m.boardform_add_question()}
      <select
        class={SELECT_CLASS}
        value=""
        data-testid="form-add-question"
        onchange={(event) => {
          add(event.currentTarget.value);
          event.currentTarget.value = '';
        }}
      >
        <option value="">{m.boardform_pick_property()}</option>
        {#each unused as property (property.id)}
          <option value={property.id}>{property.name}</option>
        {/each}
      </select>
    </label>
  {/if}
</section>
