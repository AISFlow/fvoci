<!--
  The Gantt view: cards as bars on the days of one date property, grouped like a
  table, with interactive four-kind dependency arrows (`FS`/`SS`/`FF`/`SF` and
  lag days), drag-to-reschedule, keyboard navigation, and undated card list.
-->
<script lang="ts">
  import { tick, untrack } from 'svelte';

  import BottomSheet from '$lib/components/sheet/BottomSheet.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { overlayPresentation } from '$lib/layout/presentation.ts';
  import {
    clampWidth,
    GANTT_TITLE_WIDTH,
    paneWidths,
    roomMax,
  } from '$lib/layout/pane-widths.svelte.ts';
  import PaneResizer from '$lib/layout/PaneResizer.svelte';
  import { page, pane, Room } from '$lib/layout/room.svelte.ts';
  import { datesWritable } from '$lib/logic/calendar.ts';
  import { dateOfInstant, type CalendarDate } from '$lib/logic/dates.ts';
  import type { Days } from '$lib/logic/dependencies.ts';
  import { barBox, DAY_WIDTH, xOfDay, zoomOf, type Axis } from '$lib/logic/gantt.ts';
  import type { GanttZoom } from '$lib/logic/view-members.ts';
  import { registerNewCard } from '$lib/state/new-card.ts';

  import { MinuteClock } from '../calendar/clock.svelte.ts';
  import DayPicker from '../calendar/DayPicker.svelte';
  import { UndatedColumn } from '../calendar/undated-column.svelte.ts';
  import Undated from '../calendar/Undated.svelte';
  import type { ViewProps } from '../props.ts';

  import { ArrowEdit } from './arrow-edit.svelte.ts';
  import { BarDrag } from './bar-drag.svelte.ts';
  import { BarFocus } from './bar-focus.svelte.ts';
  import { GanttChart } from './chart.svelte.ts';
  import { GanttDateChange } from './date-change.svelte.ts';
  import { DaysHold } from './days-hold.svelte.ts';
  import GanttCanvas from './GanttCanvas.svelte';
  import { ganttCardMaker } from './making.ts';
  import { daysLabel } from './names.ts';
  import RelationEditor from './RelationEditor.svelte';
  import Toolbar from './Toolbar.svelte';

  let { board, view, cards, cardHref, onOpenCard }: ViewProps = $props();

  const locale = $derived(board.workspace.locale);
  const clock = new MinuteClock();
  /** Today, on the reader's calendar. */
  const today = $derived(dateOfInstant(clock.now, board.workspace.regional.timeZone));
  /** The zoom a reader who may not change the view chose: theirs until another view is shown. */
  let ownZoom = $state<GanttZoom | undefined>(undefined);
  const zoom = $derived((board.canEdit ? undefined : ownZoom) ?? zoomOf(view.fields.ganttZoom));

  /** The box the chart scrolls in, measured: the axis is at least as long as it is wide. */
  const box = new Room();
  /** The title column leaves the days their room (`roomMax`); the stored width waits for a wider box. */
  const titleMax = $derived(roomMax(GANTT_TITLE_WIDTH, box.width));
  const titleWidth = $derived(clampWidth(paneWidths.ganttTitle, GANTT_TITLE_WIDTH.min, titleMax));

  /** The size of 1rem in pixels, at the reader's text size. */
  function rem(): number {
    return parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  }

  const minDays = $derived(Math.ceil(box.width / (DAY_WIDTH[zoom] * rem()) / 28) * 28);

  const drag: BarDrag = new BarDrag({
    axis: (): Axis => chart.axis,
    days: (cardId: string) => chart.placed.span(cardId),
    enabled: () => writable,
    templateId: () => chart.template?.id,
    scroller: () => scroller,
    titles,
    room: daysRoom,
    rem,
    ondrop: (cardId, grip, days, templateId) => {
      dateChange.drop(cardId, grip, days, templateId);
    },
  });

  const chart: GanttChart = new GanttChart({
    board: () => board,
    view: () => view,
    cards: () => cards,
    today: () => today,
    zoom: () => zoom,
    minDays: () => minDays,
    reach: (): Days | undefined => drag.reach,
  });

  /** Bars can be dragged: by someone who may edit, where they are placed by a date to set. */
  const writable = $derived(board.canEdit && datesWritable(chart.template));

  /** The bar being dragged as it is drawn meanwhile. */
  const dragged = $derived.by(() => {
    const preview = drag.preview;
    if (!preview) return undefined;
    const days = daysLabel(preview.days, locale, Number(today.slice(0, 4)), (first, last) =>
      m.gantt_days_range({ first, last }),
    );
    return {
      id: preview.id,
      first: preview.days.first,
      milestone: preview.days.first === preview.days.last,
      box: barBox(axis, preview.days),
      days,
      label: () => drag.label,
    };
  });

  const axis = $derived(chart.axis);
  /** The middle of today, in rem from the start of the axis. */
  const todayX = $derived(xOfDay(axis, today) + axis.dayWidth / 2);

  /** The box that scrolls. Reactive (raw) so arrow clipping attaches once mounted. */
  let scroller = $state.raw<HTMLElement | undefined>(undefined);

  /** How wide the column of titles is, in pixels. */
  function titles(): number {
    return scroller?.querySelector<HTMLElement>('[data-gantt-corner]')?.offsetWidth ?? 0;
  }

  /** How wide the days in sight are, in pixels: the box less the column of titles. */
  function daysRoom(): number {
    return scroller ? scroller.clientWidth - titles() : 0;
  }

  /** Scrolls the days so that the middle of `date` is `part` of the way into what is in sight. */
  function showDay(date: CalendarDate, part = 1 / 3): void {
    if (!scroller) return;
    const x = (xOfDay(axis, date) + axis.dayWidth / 2) * rem();
    scroller.scrollLeft = Math.max(0, x - daysRoom() * part);
    hold.release();
  }

  /** Another zoom: the view's where the reader may change the view, theirs for the visit where not. */
  function setZoom(next: GanttZoom): void {
    if (next === zoom) return;
    if (board.canEdit) void board.setViewFields(view.id, { ganttZoom: next }, 'ganttZoom');
    else ownZoom = next;
  }

  /** The days in sight stay in sight when the zoom or the start of the axis changes. */
  const hold = new DaysHold({
    axis: () => axis,
    today: () => today,
    scroller: () => scroller,
    room: daysRoom,
    rem,
  });

  /** Starts with today in sight, closes the undated column on focusin, and wires bar drag. */
  function attachScroller(element: HTMLElement): () => void {
    scroller = element;
    untrack(() => {
      showDay(today);
    });
    const left = (): void => {
      undated.left();
    };
    element.addEventListener('focusin', left);
    const detach = drag.attach(element);
    return () => {
      detach();
      element.removeEventListener('focusin', left);
      scroller = undefined;
    };
  }

  const focus = new BarFocus({
    chart: () => chart,
    scroller: () => scroller,
    undatedButton: () => undated.button,
    onOpenCard: (cardId: string) => {
      onOpenCard(cardId);
    },
    rem,
  });

  /** Focuses the next bar on a loop, or opens the undated list focused on its first loop card. */
  async function showLoop(): Promise<void> {
    if (chart.loopCount > 0) {
      focus.focusNext('loop');
      return;
    }
    if (!undated.open) await undated.toggle();
    await tick();
    document
      .querySelector<HTMLElement>('[data-testid="undated-list"] [data-mark="loop"]')
      ?.closest('[data-card]')
      ?.querySelector<HTMLElement>('a')
      ?.focus();
  }

  const makeCard = ganttCardMaker({
    board: () => board,
    view: () => view,
    template: () => chart.template,
    axis: () => axis,
    today: () => today,
    scroller: () => scroller,
    room: daysRoom,
    rem,
    onOpenCard: focus.openCard,
  });

  $effect(() => {
    if (!writable) return;
    return registerNewCard(view.id, makeCard);
  });

  const dateChange = new GanttDateChange({
    board: () => board,
    template: () => chart.template,
    dependency: () => chart.dependency,
    scroller: () => scroller,
    axis: () => axis,
    rem,
    daysRoom,
    showDay,
    closeUndated: () => {
      undated.open = false;
    },
    undatedButton: () => undated.button,
  });

  const relationsEditable = $derived(board.canEdit && chart.dependency !== undefined);
  const arrowEdit = new ArrowEdit({
    editable: () => relationsEditable,
    arrows: () => chart.arrows,
    hasBar: (cardId) => chart.bars.has(cardId),
    fallbackBar: () => focus.stop,
    scroller: () => scroller,
    rem,
    closeUndated: () => {
      undated.open = false;
    },
    focusBar: (cardId) => {
      focus.focusBar(cardId);
    },
  });
  const toggleParent = (cardId: string): void => {
    arrowEdit.close(cardId);
    chart.toggleParent(cardId);
  };

  const sheet = $derived(overlayPresentation(page.stage) === 'sheet');
  const undated = new UndatedColumn({
    sheet: () => sheet,
    onOpenCard: (cardId: string) => {
      onOpenCard(cardId);
    },
  });

  const undatedRows = $derived({
    placed: chart.placed,
    templates: board.board?.cardProperties ?? [],
    shownProperties: view.fields.shownProperties,
    users: board.workspace.users,
    board,
    cardHref,
    hint: (property: string) => m.gantt_undated_hint({ property }),
    loops: chart.undatedLoops,
  });
</script>

<div
  data-testid="gantt"
  data-settling={dateChange.writing > 0 ? '' : undefined}
  data-autoshift={writable && chart.dependency !== undefined && dateChange.autoShift
    ? ''
    : undefined}
  data-zoom={zoom}
  data-first={axis.first}
  data-last={axis.last}
  data-edges={chart.relations.edges.length}
  data-late={chart.relations.late.size}
  class="flex h-full min-h-0 flex-col [--gantt-row:2.25rem] [--gantt-title:7rem] @columns/pane:[--gantt-title:var(--gantt-title-wide,14rem)] roomy:[--gantt-row:2.75rem]"
  style:--gantt-title-wide="{titleWidth}px"
  style:--gantt-width="{axis.width}rem"
>
  <p class="sr-only" role="status" aria-live="polite" data-testid="gantt-autoshift-status">
    {dateChange.status}
  </p>
  <Toolbar
    ontoday={() => {
      showDay(today);
    }}
    related={chart.dependency !== undefined}
    late={chart.relations.late.size}
    onlate={() => {
      focus.focusNext('late');
    }}
    loops={chart.loopCount > 0 ? chart.loopCount : chart.undatedLoops.size}
    loopsUndated={chart.loopCount === 0}
    onloop={() => void showLoop()}
    {zoom}
    onzoom={setZoom}
    {writable}
    autoShift={dateChange.autoShift}
    onAutoShift={dateChange.setAutoShift}
    undated={chart.placed.undated.length}
    undatedLoops={chart.loopCount > 0 ? chart.undatedLoops.size : 0}
    undatedCard={focus.openedUndated}
    undatedOpen={undated.open}
    bind:undatedButton={undated.button}
    onundated={() => void undated.toggle()}
  />

  <!-- Measured here, outside the scrollbars of the box inside: the width does not depend on them. -->
  <div class="relative flex min-h-0 flex-1 flex-col" {@attach box.attach}>
    {#if box.measured}
      <GanttCanvas
        {board}
        {chart}
        {axis}
        {today}
        {todayX}
        {locale}
        boxWidth={box.width}
        {writable}
        {relationsEditable}
        {scroller}
        {attachScroller}
        {focus}
        {arrowEdit}
        {dragged}
        {cardHref}
        ontoggle={toggleParent}
        onChangeDate={dateChange.change}
      />
    {/if}

    {#if box.measured}
      <!-- Shown whenever the title column is the wide one, a compact page too (a phone on its side). -->
      <PaneResizer
        testId="gantt-title-resizer"
        placement="overlay"
        visible={pane.columns}
        class="top-0 bottom-3 left-(--gantt-title) z-30 -translate-x-1/2"
        label={m.gantt_resize_title()}
        value={titleWidth}
        min={GANTT_TITLE_WIDTH.min}
        max={titleMax}
        onChange={(px: number) => {
          paneWidths.setGanttTitleWidth(px);
        }}
        onReset={() => {
          paneWidths.resetGanttTitleWidth();
        }}
      />
    {/if}

    {#if undated.open && !sheet}
      <div
        data-testid="undated-panel"
        class="absolute inset-y-0 right-0 z-40 flex w-80 max-w-full flex-col border-l bg-background pb-(--safe-bottom) shadow-lg"
        {@attach undated.attach}
      >
        <Undated
          {...undatedRows}
          onOpenCard={(cardId: string) => void undated.openCard(cardId)}
          onclose={undated.close}
        />
      </div>
    {/if}
  </div>
</div>

<DayPicker
  bind:cardId={dateChange.cardId}
  bind:open={dateChange.open}
  line={dateChange.row}
  board={dateChange.pickerBoard}
  placed={chart.placed}
  template={chart.template}
  selected={dateChange.cardId ? (chart.placed.span(dateChange.cardId)?.first ?? today) : today}
  {today}
  {sheet}
  onmoved={dateChange.moved}
  onclosed={() => void dateChange.closed()}
/>

<RelationEditor
  bind:arrow={arrowEdit.editing}
  bind:open={arrowEdit.open}
  anchor={arrowEdit.anchor}
  {board}
  dependencyPropertyId={chart.dependency?.id}
  {sheet}
  onclosed={arrowEdit.closed}
/>

{#if sheet}
  <BottomSheet
    bind:open={undated.open}
    returnFocus={() => undated.button}
    title={m.calendar_undated_count({ count: chart.placed.undated.length })}
  >
    <Undated {...undatedRows} onOpenCard={(cardId: string) => void undated.openCard(cardId)} />
  </BottomSheet>
{/if}
