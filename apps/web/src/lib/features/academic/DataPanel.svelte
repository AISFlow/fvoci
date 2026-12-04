<!--
  The studio's data tab: a `.csv` or `.tsv` file, cells pasted from a
  spreadsheet, or the example dataset; what was read (rows, columns, the
  numeric ones); the 1%/99% winsorizing switch; and the codebook of the
  numeric variables. Files are read here, in the browser, and go nowhere:
  one over the limit is refused before it is read, and one read after
  another was chosen, cells were pasted, or the example was taken is let
  go. The file field is a plain one, nothing bound to its value: it is
  cleared at once, so the same file can be chosen again.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Label } from '$lib/ui/label/index.js';
  import { Textarea } from '$lib/ui/textarea/index.js';

  import CodebookEditor from './CodebookEditor.svelte';
  import { exampleCsv } from './data/example.ts';
  import { LIMITS, type DelimitedProblem } from './data/delimited.ts';
  import { FILE_FIELD } from './file-field.ts';
  import type { StudioState } from './studio.svelte.ts';

  interface Props {
    studio: StudioState;
  }

  let { studio }: Props = $props();

  const uid = $props.id();
  let pasted = $state('');
  let unreadable = $state(false);
  /** What was loaded last, a file chosen or not: what an earlier choice reads after it is not loaded. */
  let reading = 0;

  const PROBLEMS: Record<DelimitedProblem, () => string> = {
    empty: m.academic_data_problem_empty,
    'too-large': m.academic_data_problem_too_large,
    'too-many-rows': m.academic_data_problem_too_many_rows,
    'too-many-columns': m.academic_data_problem_too_many_columns,
  };

  const problem = $derived(
    unreadable
      ? m.academic_data_unreadable()
      : studio.loadProblem
        ? PROBLEMS[studio.loadProblem]()
        : '',
  );

  async function chooseFile(event: Event & { currentTarget: HTMLInputElement }): Promise<void> {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    // The body it was chosen for, whichever the studio shows when it is read.
    const target = studio;
    reading += 1;
    const ticket = reading;
    unreadable = false;
    if (file.size > LIMITS.bytes) {
      target.loadProblem = 'too-large';
      return;
    }
    try {
      const text = await file.text();
      if (ticket === reading) target.load(text, file.name);
    } catch {
      if (ticket === reading) unreadable = true;
    }
  }

  function loadPasted(): void {
    reading += 1;
    unreadable = false;
    if (studio.load(pasted, m.academic_data_pasted())) pasted = '';
  }

  function loadExample(): void {
    reading += 1;
    unreadable = false;
    studio.load(exampleCsv(), m.academic_data_example_name());
  }
</script>

<div class="grid min-w-0 gap-4">
  <div class="grid gap-1.5">
    <Label for="{uid}-file">{m.academic_data_file()}</Label>
    <input
      id="{uid}-file"
      type="file"
      accept=".csv,.tsv,.txt,text/csv,text/tab-separated-values"
      class={FILE_FIELD}
      data-testid="academic-data-file"
      onchange={(event) => void chooseFile(event)}
    />
  </div>

  <div class="grid gap-1.5">
    <Label for="{uid}-paste">{m.academic_data_paste()}</Label>
    <Textarea
      id="{uid}-paste"
      bind:value={pasted}
      rows={4}
      class="max-h-40 font-mono"
      placeholder={m.academic_data_paste_placeholder()}
      data-testid="academic-data-paste"
    />
    <div class="flex flex-wrap gap-2">
      <Button
        variant="secondary"
        class="roomy:min-h-touch"
        disabled={pasted.trim() === ''}
        onclick={loadPasted}
      >
        {m.academic_data_load()}
      </Button>
      <Button variant="outline" class="roomy:min-h-touch" onclick={loadExample}>
        {m.academic_data_example()}
      </Button>
    </div>
  </div>

  {#if problem}
    <p role="alert" class="text-sm text-destructive">{problem}</p>
  {/if}

  {#if studio.raw}
    <p class="text-sm text-muted-foreground" data-testid="academic-data-summary">
      {m.academic_data_summary({
        source: studio.source,
        rows: studio.raw.rows,
        columns: studio.raw.columns.length,
        numeric: studio.numeric.length,
      })}
    </p>
    <label class="flex items-center gap-2 text-sm roomy:min-h-touch">
      <input
        type="checkbox"
        class="size-4 accent-primary"
        bind:checked={studio.winsorize}
        data-testid="academic-winsorize"
      />
      {m.academic_winsorize()}
    </label>
  {/if}

  <CodebookEditor {studio} />
</div>
