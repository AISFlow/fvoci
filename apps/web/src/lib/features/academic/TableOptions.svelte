<!--
  What kind of table the studio builds and how it prints: the kind, the
  caption, the decimals and the stars, and for a regression the errors, what
  the parentheses hold and the constant; for a correlation whether Spearman's
  ρ fills the upper triangle.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import type { StudioState, TableKind } from './studio.svelte.ts';
  import { DECIMALS, type Decimals } from './table/format.ts';

  interface Props {
    studio: StudioState;
  }

  let { studio }: Props = $props();

  const uid = $props.id();
  const field =
    'h-9 w-full rounded-md border border-input-border bg-background px-3 text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 fine:md:text-sm roomy:min-h-touch';
  const check = 'flex items-center gap-2 text-sm roomy:min-h-touch';

  const KINDS: { value: TableKind; label: () => string }[] = [
    { value: 'descriptive', label: m.academic_kind_descriptive },
    { value: 'correlation', label: m.academic_kind_correlation },
    { value: 'regression', label: m.academic_kind_regression },
  ];
</script>

<div class="grid min-w-0 gap-3 sm:grid-cols-2">
  <div class="grid gap-1.5">
    <Label for="{uid}-kind">{m.academic_table_kind()}</Label>
    <select
      id="{uid}-kind"
      class={field}
      bind:value={
        () => studio.kind,
        (kind: TableKind) => {
          studio.setKind(kind);
        }
      }
      data-testid="academic-kind"
    >
      {#each KINDS as kind (kind.value)}
        <option value={kind.value}>{kind.label()}</option>
      {/each}
    </select>
  </div>
  <div class="grid gap-1.5">
    <Label for="{uid}-decimals">{m.academic_table_decimals()}</Label>
    <select
      id="{uid}-decimals"
      class={field}
      bind:value={
        () => String(studio.decimals),
        (value: string) => (studio.decimals = Number(value) as Decimals)
      }
    >
      {#each DECIMALS as decimals (decimals)}
        <option value={String(decimals)}>{decimals}</option>
      {/each}
    </select>
  </div>
  <div class="grid gap-1.5 sm:col-span-2">
    <Label for="{uid}-caption">{m.academic_table_caption()}</Label>
    <Input
      id="{uid}-caption"
      bind:value={studio.caption}
      placeholder={studio.kind === 'descriptive'
        ? m.academic_caption_descriptive()
        : studio.kind === 'correlation'
          ? m.academic_caption_correlation()
          : m.academic_caption_regression()}
      class="roomy:min-h-touch"
    />
  </div>

  {#if studio.kind === 'regression'}
    <div class="grid gap-1.5">
      <Label for="{uid}-vce">{m.academic_reg_vce()}</Label>
      <select id="{uid}-vce" class={field} bind:value={studio.vce} data-testid="academic-vce">
        <option value="hc1">{m.academic_vce_hc1()}</option>
        <option value="classical">{m.academic_vce_classical()}</option>
      </select>
    </div>
    <div class="grid gap-1.5">
      <Label for="{uid}-show">{m.academic_reg_show()}</Label>
      <select id="{uid}-show" class={field} bind:value={studio.show}>
        <option value="t">{m.academic_show_t()}</option>
        <option value="se">{m.academic_show_se()}</option>
      </select>
    </div>
  {/if}

  <div class="flex flex-wrap gap-x-4 gap-y-1 sm:col-span-2">
    {#if studio.kind !== 'descriptive'}
      <label class={check}>
        <input type="checkbox" class="size-4 accent-primary" bind:checked={studio.stars} />
        {m.academic_table_stars()}
      </label>
    {/if}
    {#if studio.kind === 'correlation'}
      <label class={check}>
        <input type="checkbox" class="size-4 accent-primary" bind:checked={studio.spearmanAbove} />
        {m.academic_corr_spearman()}
      </label>
    {/if}
    {#if studio.kind === 'regression'}
      <label class={check}>
        <input type="checkbox" class="size-4 accent-primary" bind:checked={studio.intercept} />
        {m.academic_reg_intercept()}
      </label>
    {/if}
  </div>
</div>
