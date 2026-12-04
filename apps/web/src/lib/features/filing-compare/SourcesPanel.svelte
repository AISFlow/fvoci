<!--
  The studio's first tab: a sample pair to try at once (a DART auditor's
  report and notes, or a 10-K with its critical audit matters), the two
  years' filings, and the button that compares them.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  import PeriodField from './PeriodField.svelte';
  import type { SampleKind } from './samples/index.ts';
  import type { FilingStudio } from './studio.svelte.ts';

  interface Props {
    studio: FilingStudio;
  }

  let { studio }: Props = $props();

  const SAMPLE_BUTTONS: { kind: SampleKind; label: () => string }[] = [
    { kind: 'dart', label: m.filing_sample_dart },
    { kind: 'sec', label: m.filing_sample_sec },
  ];

  const uid = $props.id();
  const busy = $derived(studio.prior.reading || studio.current.reading);
</script>

<div class="grid min-w-0 gap-4">
  <section class="grid min-w-0 gap-1.5" aria-labelledby="{uid}-samples">
    <h3 id="{uid}-samples" class="text-sm font-semibold">{m.filing_samples()}</h3>
    <div class="flex flex-wrap gap-2">
      {#each SAMPLE_BUTTONS as sample (sample.kind)}
        <!-- A sample's name wraps on a phone rather than widening the panel past the screen. -->
        <Button
          variant="outline"
          class="h-auto min-h-8 max-w-full shrink py-2 text-start whitespace-normal roomy:min-h-touch"
          data-testid="filing-sample-{sample.kind}"
          onclick={() => {
            studio.useSample(sample.kind);
          }}
        >
          {sample.label()}
        </Button>
      {/each}
    </div>
  </section>

  <div class="grid min-w-0 gap-4 sm:grid-cols-2">
    <PeriodField
      source={studio.prior}
      heading={m.filing_prior()}
      placeholder={m.filing_period_prior_placeholder()}
      testId="filing-prior"
    />
    <PeriodField
      source={studio.current}
      heading={m.filing_current()}
      placeholder={m.filing_period_current_placeholder()}
      testId="filing-current"
    />
  </div>

  {#if studio.missing}
    <p role="alert" class="text-sm text-destructive">{m.filing_compare_needs()}</p>
  {/if}
  <div class="flex flex-wrap gap-2">
    <Button
      class="roomy:min-h-touch"
      disabled={busy}
      data-testid="filing-compare"
      onclick={() => studio.compare()}
    >
      {m.filing_compare()}
    </Button>
  </div>
</div>
