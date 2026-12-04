<!--
  What to do with a comparison: put its summary (a heading, the matrix of
  changes, the key changes as callouts, the figures) into the body the studio
  was opened from, refused with a word when it is larger than a shared body
  takes in one change, or save its whole report as Markdown, Word or Hangul.
-->
<script lang="ts">
  import type { Editor } from '@tiptap/core';

  import { canWriteNow, type Inserted } from '$lib/editor/body-insert.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { Button } from '$lib/ui/button/index.js';

  import type { Comparison } from './compare/compare.ts';
  import { insertSummary } from './report/body.ts';
  import { buildReport, FILE_SCOPE } from './report/model.ts';
  import { saveReport, type ReportFile } from './report/output.ts';
  import { reportWords } from './words.ts';

  interface Props {
    comparison: Comparison;
    /** The editor of the body now: made anew when its room is joined again. */
    editor: Editor | undefined;
    onSaid: (text: string) => void;
  }

  let { comparison, editor, onSaid }: Props = $props();

  const uid = $props.id();

  const FILES: { kind: ReportFile; label: () => string }[] = [
    { kind: 'md', label: m.filing_download_md },
    { kind: 'docx', label: m.filing_download_docx },
    { kind: 'hwpx', label: m.filing_download_hwpx },
  ];

  const SAID: Record<Inserted, () => string> = {
    inserted: m.filing_inserted,
    'too-large': m.filing_too_large_to_insert,
    'not-writable': m.filing_not_inserted,
  };

  function save(kind: ReportFile): void {
    const name = saveReport(kind, buildReport(comparison, reportWords(), FILE_SCOPE));
    onSaid(m.filing_downloaded({ name }));
  }
</script>

<section class="grid gap-1.5" aria-labelledby="{uid}-actions">
  <h3 id="{uid}-actions" class="text-sm font-semibold">{m.filing_actions()}</h3>
  <div class="flex flex-wrap gap-2" data-testid="filing-actions">
    <Button
      class="roomy:min-h-touch"
      disabled={!canWriteNow(editor)}
      data-testid="filing-insert"
      onclick={() => {
        onSaid(SAID[insertSummary(editor, comparison, reportWords())]());
      }}
    >
      {m.filing_insert()}
    </Button>
    {#each FILES as file (file.kind)}
      <Button
        variant="outline"
        class="roomy:min-h-touch"
        data-testid="filing-download-{file.kind}"
        onclick={() => {
          save(file.kind);
        }}
      >
        {file.label()}
      </Button>
    {/each}
  </div>
</section>
