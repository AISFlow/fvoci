<!--
  One year's filing: what the reader calls the year, a file chosen (read
  here, in the browser, and refused before it is read when it is too large),
  or text pasted. What was read is said under it; a file read takes the
  place of what was pasted, and typing takes the place of a file. The file
  field is a plain one, nothing bound to its value: it is cleared at once,
  so the same file can be chosen again.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import { FILE_FIELD } from './fields.ts';
  import { FILE_ACCEPT } from './parse/limits.ts';
  import type { ReadProblem } from './parse/read.ts';
  import type { PeriodSource } from './studio.svelte.ts';

  interface Props {
    source: PeriodSource;
    /** The year's heading: prior or current. */
    heading: string;
    placeholder: string;
    testId: string;
  }

  let { source, heading, placeholder, testId }: Props = $props();

  const uid = $props.id();
  const count = new Intl.NumberFormat();

  const PROBLEMS: Record<ReadProblem, () => string> = {
    'too-large': m.filing_problem_too_large,
    unreadable: m.filing_problem_unreadable,
    unsupported: m.filing_problem_unsupported,
    empty: m.filing_problem_empty,
  };

  const read = $derived(source.source);

  function chooseFile(event: Event & { currentTarget: HTMLInputElement }): void {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = '';
    if (file) void source.readFile(file);
  }
</script>

<fieldset class="grid min-w-0 gap-3" data-testid={testId}>
  <legend class="mb-1 text-sm font-semibold">{heading}</legend>
  <div class="grid gap-1.5">
    <Label for="{uid}-period">{m.filing_period()}</Label>
    <Input
      id="{uid}-period"
      bind:value={source.period}
      {placeholder}
      class="roomy:min-h-touch"
      data-testid="{testId}-period"
    />
  </div>
  <div class="grid gap-1.5">
    <Label for="{uid}-file">{m.filing_file()}</Label>
    <input
      id="{uid}-file"
      type="file"
      accept={FILE_ACCEPT}
      class={FILE_FIELD}
      data-testid="{testId}-file"
      onchange={chooseFile}
    />
  </div>
  <div class="grid gap-1.5">
    <Label for="{uid}-paste">{m.filing_paste()}</Label>
    <Textarea
      id="{uid}-paste"
      bind:value={source.pasted}
      oninput={() => {
        source.typed();
      }}
      rows={4}
      class="max-h-40"
      placeholder={m.filing_paste_placeholder()}
      data-testid="{testId}-paste"
    />
  </div>
  {#if source.reading}
    <p class="text-sm text-muted-foreground">{m.filing_reading()}</p>
  {:else if source.problem}
    <p role="alert" class="text-sm text-destructive">{PROBLEMS[source.problem]()}</p>
  {:else if read}
    <p class="text-sm text-muted-foreground" data-testid="{testId}-read">
      {m.filing_source_read({
        source: read.name || m.filing_source_pasted(),
        chars: count.format(read.text.length),
      })}
    </p>
  {/if}
</fieldset>
