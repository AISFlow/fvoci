<!--
  The models of a regression table, (1) … (k): for each its dependent
  variable, its regressors (the numeric columns but the dependent one), and
  the fixed effects it absorbs (any column: an industry, a year). A model is
  added as a copy of the last, to vary one thing at a time.
-->
<script lang="ts">
  import PlusIcon from '@lucide/svelte/icons/plus';
  import XIcon from '@lucide/svelte/icons/x';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import { labelOf } from './data/codebook.ts';
  import type { OlsProblem } from './stats/ols.ts';
  import { MAX_MODELS, type StudioState } from './studio.svelte.ts';
  import type { FailedModel } from './table-words.ts';
  import type { ModelSpec } from './table/regression-table.ts';

  interface Props {
    studio: StudioState;
    /** The models that could not be fitted, and why. */
    failed: readonly FailedModel[];
  }

  let { studio, failed }: Props = $props();

  const uid = $props.id();
  const field =
    'h-9 w-full rounded-md border border-input-border bg-background px-3 text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 fine:md:text-sm roomy:min-h-touch';

  function toggle(list: string[], name: string, on: boolean): string[] {
    return on
      ? [...list.filter((each) => each !== name), name]
      : list.filter((each) => each !== name);
  }

  /** What each reason a model was not fitted says (one with no regressors is left out before it is fitted). */
  const REASONS: Record<OlsProblem, (number: number) => string> = {
    'no-regressors': (number) => m.academic_reg_failed({ number }),
    'too-few-observations': (number) => m.academic_reg_failed({ number }),
    collinear: (number) => m.academic_reg_collinear({ number }),
    'not-converged': (number) => m.academic_reg_not_converged({ number }),
  };

  /** Why model `number` could not be fitted, in words; empty when it was. */
  function failure(number: number): string {
    const found = failed.find((each) => each.number === number);
    return found ? REASONS[found.problem](number) : '';
  }

  /** A dependent variable is neither a regressor of its model nor a fixed effect it absorbs. */
  function setDependent(model: ModelSpec, value: string): void {
    model.dependent = value;
    model.regressors = model.regressors.filter((each) => each !== value);
    model.fixedEffects = model.fixedEffects.filter((each) => each !== value);
  }
</script>

{#snippet choices(model: ModelSpec, names: readonly string[], kind: 'regressors' | 'fixedEffects')}
  <div class="flex flex-wrap gap-x-4 gap-y-1">
    {#each names as name (name)}
      <label class="flex min-w-0 items-center gap-2 text-sm roomy:min-h-touch">
        <input
          type="checkbox"
          class="size-4 shrink-0 accent-primary"
          checked={model[kind].includes(name)}
          onchange={(event: Event & { currentTarget: HTMLInputElement }) => {
            model[kind] = toggle(model[kind], name, event.currentTarget.checked);
          }}
        />
        <span class="break-all">
          {kind === 'regressors' ? labelOf(studio.codebook, name) : name}
        </span>
      </label>
    {/each}
  </div>
{/snippet}

<div class="grid min-w-0 gap-3" data-testid="academic-models">
  {#each studio.models as model, index (model.id)}
    {@const why = failure(index + 1)}
    <fieldset
      class="grid min-w-0 gap-2 rounded-lg border border-border p-3"
      data-testid="academic-model"
    >
      <!-- The legend names the group, so it comes first; drawn, it would sit in the border, so the title is drawn apart. -->
      <legend class="sr-only">{m.academic_reg_model({ number: index + 1 })}</legend>
      <div class="flex items-center justify-between gap-2">
        <p class="text-sm font-medium" aria-hidden="true">
          {m.academic_reg_model({ number: index + 1 })}
        </p>
        {#if studio.models.length > 1}
          <Button
            variant="ghost"
            size="icon-sm"
            class="roomy:size-touch"
            aria-label={m.academic_reg_remove({ number: index + 1 })}
            onclick={() => {
              studio.removeModel(model.id);
            }}
          >
            <XIcon />
          </Button>
        {/if}
      </div>
      <div class="grid gap-1.5">
        <Label for="{uid}-{model.id}-y">{m.academic_reg_dependent()}</Label>
        <select
          id="{uid}-{model.id}-y"
          class={field}
          value={model.dependent}
          onchange={(event: Event & { currentTarget: HTMLSelectElement }) => {
            setDependent(model, event.currentTarget.value);
          }}
        >
          {#each studio.numeric as name (name)}
            <option value={name}>{labelOf(studio.codebook, name)}</option>
          {/each}
        </select>
      </div>
      <p class="text-sm">{m.academic_reg_regressors()}</p>
      {@render choices(
        model,
        studio.numeric.filter(
          (name) => name !== model.dependent && !model.fixedEffects.includes(name),
        ),
        'regressors',
      )}
      <p class="text-sm">{m.academic_reg_fixed_effects()}</p>
      {@render choices(
        model,
        studio.columns.filter(
          (name) => name !== model.dependent && !model.regressors.includes(name),
        ),
        'fixedEffects',
      )}
      {#if why}
        <p role="status" class="text-sm text-destructive">{why}</p>
      {/if}
    </fieldset>
  {/each}
  <Button
    variant="outline"
    class="justify-self-start roomy:min-h-touch"
    disabled={studio.models.length >= MAX_MODELS || studio.numeric.length === 0}
    onclick={() => {
      studio.addModel();
    }}
  >
    <PlusIcon />
    {m.academic_reg_add()}
  </Button>
</div>
