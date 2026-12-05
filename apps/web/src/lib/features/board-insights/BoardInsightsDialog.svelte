<!--
  The insights of a board, loaded on their first opening (the board page's
  `LazyDialog`): the headline counts, how the cards are spread over a
  property, who has how many, when they are due, and the numbers of a number
  property. They are counted in the browser from the cards the board has
  loaded, all of them or those the view shows; nothing is asked of or sent
  to the server, so every reader of the board has them, one who came by a
  public link too. A reader who may edit the board can also narrow the view
  to the cards of a part.

  A part pressed lists its cards under its chart; one of them opens on the
  board (the dialog closes, its entry in the history given to the card). The
  report copies as Markdown, and each chart saves as an SVG file of its own.
  A window on a wide screen, the whole screen on a phone; "Back" closes it.
-->
<script lang="ts">
  import { untrack } from 'svelte';

  import XIcon from '@lucide/svelte/icons/x';

  import CopyButton from '$lib/components/copy-button/CopyButton.svelte';
  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import { page } from '$lib/layout/room.svelte.ts';
  import type { BoardView, Card } from '$lib/logic/wire.ts';
  import type { BoardStore } from '$lib/state/board.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';

  import DeadlineSection from './DeadlineSection.svelte';
  import DistributionSection from './DistributionSection.svelte';
  import DrillDown from './DrillDown.svelte';
  import { narrowedFilter, showsEvery } from './insights-filter.ts';
  import { todayAndWeekEnd } from './insights-math.ts';
  import { markdownReport } from './insights-report.ts';
  import { InsightsState, type Scope, type SectionId } from './insights-state.svelte.ts';
  import { saveChartSvg } from './insights-svg.ts';
  import { formatsOf, kpiTiles, namesOf } from './insights-texts.ts';
  import KpiStrip from './KpiStrip.svelte';
  import NumbersTable from './NumbersTable.svelte';
  import PropertySelect from './PropertySelect.svelte';
  import WorkloadSection from './WorkloadSection.svelte';

  interface Props {
    open: boolean;
    board: BoardStore;
    view: BoardView;
    /** The cards the view shows now: its filter, the reader's quick filters, and the search. */
    viewCards: readonly Card[];
    onOpenCard: (cardId: string) => void;
  }

  let { open = $bindable(), board, view, viewCards, onOpenCard }: Props = $props();

  const compact = $derived(page.stage === 'compact');
  /** The moment the counts are of: when the dialog was last opened. */
  let nowMs = $state(Date.now());
  /** What came of the last action, for the status line. */
  let said = $state('');
  let content = $state<HTMLElement | null>(null);

  const workspace = $derived(board.workspace);
  const format = $derived(formatsOf(workspace.locale));
  const boardTitle = $derived(board.board?.title || m['Sidebar.untitled-board']());
  const viewTitle = $derived(view.title || m['Sidebar.untitled-view']());
  const clock = $derived({
    nowMs,
    timeZone: workspace.regional.timeZone,
    weekStart: workspace.regional.weekStart,
  });

  const insights = new InsightsState(() => ({
    board: {
      properties: board.board?.cardProperties ?? [],
      doneWhen: board.board?.doneWhen,
      dueDatePropertyId: board.board?.dueDatePropertyId,
    },
    allCards: board.realCards,
    viewCards,
    viewGroupBy: view.fields.groupBy,
    clock,
    names: namesOf(
      (userId) =>
        workspace.user(userId) ?? (userId === workspace.me?.id ? workspace.me : undefined),
    ),
    parents: new Set(board.cardsById.keys()),
    other: m.insights_other(),
  }));

  const scopes = $derived<[Scope, string][]>([
    ['view', m.insights_scope_view()],
    ['all', m.insights_scope_all()],
  ]);
  const tiles = $derived(kpiTiles(insights.kpis, format));
  const report = $derived(
    markdownReport(
      {
        board: boardTitle,
        scope: insights.scope === 'all' ? m.insights_scope_all() : m.insights_scope_view(),
        today: todayAndWeekEnd(clock).today,
        kpis: insights.kpis,
        distribution: insights.distribution,
        workload: insights.workload,
        horizon: insights.horizon,
        numbers: insights.numbers,
      },
      format,
    ),
  );
  const drill = $derived(insights.drill);
  const drillCards = $derived(
    (drill?.cardIds ?? []).flatMap((id) => {
      const card = board.cardsById.get(id);
      return card ? [{ id, title: card.title }] : [];
    }),
  );

  closeOnBack(
    () => open,
    () => {
      open = false;
    },
  );

  /** Each time the dialog opens: the counts are of now, and nothing has been said yet. */
  function opened(): void {
    untrack(() => {
      nowMs = Date.now();
      said = '';
    });
  }

  /** Opens a card on the board: the board's address first, which takes the dialog's entry. */
  function openCard(cardId: string): void {
    onOpenCard(cardId);
    open = false;
  }

  /** The view's filter narrowed to the part listed, where a filter can say it and the server keeps it. */
  const narrowed = $derived(
    drill && drill.filters.length > 0
      ? narrowedFilter(view.fields.filter, drill.filters)
      : undefined,
  );

  /**
   * Whether the view can be narrowed to the part listed: by an editor, to a part a filter
   * can say whose cards the view shows already, so that the view then shows the cards the
   * list did. Of the whole board, a card its filter, a quick filter or the search hides is not.
   */
  const filterable = $derived(
    board.canEdit &&
      drill !== undefined &&
      narrowed !== undefined &&
      showsEvery(drill.cardIds, viewCards),
  );

  function filterView(): void {
    if (!narrowed || !filterable) return;
    void board.setViewFields(view.id, { filter: narrowed }, 'filter');
    open = false;
  }

  /** Saves a chart, and says the name of the file as it was saved. */
  function download(svg: SVGSVGElement, title: string): void {
    if (!content) return;
    said = m.insights_saved_svg({
      name: saveChartSvg(svg, title, `${boardTitle} ${title}`, content),
    });
  }
</script>

{#snippet drillOf(section: SectionId)}
  {#if drill?.selection.section === section}
    <DrillDown
      title={m.insights_drill_title({ label: drill.label, count: format.count(drillCards.length) })}
      cards={drillCards}
      onFilter={filterable ? filterView : undefined}
      onOpen={openCard}
      onClose={() => {
        insights.selection = undefined;
      }}
    />
  {/if}
{/snippet}

<Dialog.Root bind:open>
  <Dialog.Content
    bind:ref={content}
    {@attach opened}
    data-testid="board-insights"
    data-frame={compact ? 'full' : 'dialog'}
    showCloseButton={false}
    class={[
      'flex flex-col gap-0 p-0',
      compact
        ? 'top-0 left-0 h-dvh max-w-none translate-x-0 translate-y-0 rounded-none pt-(--safe-top) pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) ring-0 sm:max-w-none'
        : 'left-[calc(50%+(var(--safe-left)-var(--safe-right))/2)] max-h-[calc(100dvh-2rem-var(--safe-top)-var(--safe-bottom)-var(--keyboard))] w-[min(46rem,calc(100%-2rem-var(--safe-left)-var(--safe-right)))] max-w-none sm:max-w-none',
    ]}
  >
    <Dialog.Header class="shrink-0 flex-row items-start gap-2 border-b py-2 pr-2 pl-4">
      <div class="min-w-0 flex-1 py-1">
        <Dialog.Title class="pr-0 text-base font-semibold">{m.insights_title()}</Dialog.Title>
        <Dialog.Description class="text-muted-foreground">
          {m.insights_description({ board: boardTitle, view: viewTitle })}
        </Dialog.Description>
      </div>
      <Dialog.Close>
        {#snippet child({ props }: { props: Record<string, unknown> })}
          <IconButton {...props} label={m.ui_close()} data-testid="close-insights">
            <XIcon />
          </IconButton>
        {/snippet}
      </Dialog.Close>
    </Dialog.Header>
    <div class="body">
      <div class="toolbar">
        <div role="group" aria-label={m.insights_scope()} class="flex flex-wrap gap-1">
          {#each scopes as [scope, word] (scope)}
            <Button
              variant="outline"
              aria-pressed={insights.scope === scope}
              data-testid="insights-scope-{scope}"
              class="shrink-0 gap-1.5 px-2.5 aria-pressed:border-primary aria-pressed:bg-primary/10 aria-pressed:text-primary roomy:h-touch roomy:px-3"
              onclick={() => {
                insights.scope = scope;
              }}
            >
              {word}
            </Button>
          {/each}
        </div>
        <CopyButton
          text={report}
          label={m.insights_copy_markdown()}
          class="roomy:min-h-touch"
          testId="insights-copy-markdown"
          onCopied={() => (said = m.insights_copied_markdown())}
          onFailed={() => (said = m.insights_copy_failed())}
        />
      </div>
      <KpiStrip {tiles} />
      {#if insights.cards.length === 0}
        <p class="text-sm text-muted-foreground" data-testid="insights-empty">
          {m.insights_empty()}
        </p>
      {/if}
      <DistributionSection {insights} {format} {drillOf} onDownload={download} />
      <WorkloadSection {insights} {format} {drillOf} onDownload={download} />
      <DeadlineSection {insights} {format} {drillOf} onDownload={download} />
      {#if insights.numbers && insights.number}
        <section class="numbers" aria-label={m.insights_numbers()} data-testid="insights-numbers">
          <h3 class="text-base font-semibold">{m.insights_numbers()}</h3>
          <PropertySelect
            label={m.insights_number_property()}
            properties={insights.numberProperties}
            value={insights.number.id}
            testId="insights-number-property"
            onchange={(id: string) => {
              insights.numberId = id;
            }}
          />
          <NumbersTable numbers={insights.numbers} {format} />
        </section>
      {/if}
    </div>
    <p class="status text-sm" role="status" data-testid="insights-status">{said}</p>
  </Dialog.Content>
</Dialog.Root>

<style>
  .body {
    display: grid;
    align-content: start;
    gap: 1rem;
    min-height: 0;
    min-width: 0;
    flex: 1 1 auto;
    padding: 1rem;
    overflow-x: hidden;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .numbers {
    display: grid;
    gap: 0.75rem;
    min-width: 0;
    padding: 0.75rem;
    border: 1px solid var(--border);
    border-radius: 0.75rem;
  }
  .status {
    flex: none;
    min-height: 1.75rem;
    padding: 0.25rem 1rem;
    border-top: 1px solid var(--border);
    color: var(--muted-foreground);
  }
  /* Kept in the page while empty, as a live region made with its words is often not read. */
  .status:empty {
    min-height: 0;
    padding: 0;
    border-top-color: transparent;
  }
</style>
