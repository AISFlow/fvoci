<!--
  Scrollable timeline canvas of the Gantt view: axis header, week/month/today
  grid lines, dependency arrows and controls, and grouped card bar rows.
-->
<script lang="ts">
  import type { Attachment } from 'svelte/attachments';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { CalendarDate } from '$lib/logic/dates.ts';
  import type { Axis, BarBox } from '$lib/logic/gantt.ts';
  import type { BoardStore } from '$lib/state/board.svelte.ts';

  import CardMenu from '../calendar/CardMenu.svelte';

  import ArrowControls from './ArrowControls.svelte';
  import type { ArrowEdit } from './arrow-edit.svelte.ts';
  import Arrows from './Arrows.svelte';
  import AxisHeader from './AxisHeader.svelte';
  import type { BarFocus } from './bar-focus.svelte.ts';
  import BarRow from './BarRow.svelte';
  import type { GanttChart } from './chart.svelte.ts';
  import GroupRow from './GroupRow.svelte';

  interface DraggedBar {
    id: string;
    first: string;
    milestone?: boolean;
    box: BarBox;
    days: string;
    label: () => { x: number; part: number } | undefined;
  }

  interface Props {
    board: BoardStore;
    chart: GanttChart;
    axis: Axis;
    today: CalendarDate;
    todayX: number;
    locale: string;
    boxWidth: number;
    writable: boolean;
    relationsEditable: boolean;
    scroller: HTMLElement | undefined;
    attachScroller: Attachment<HTMLElement>;
    focus: BarFocus;
    arrowEdit: ArrowEdit;
    dragged: DraggedBar | undefined;
    milestones?: boolean;
    cardHref: (cardId: string) => string;
    ontoggle: (cardId: string) => void;
    onChangeDate: (cardId: string) => Promise<void>;
  }

  let {
    board,
    chart,
    axis,
    today,
    todayX,
    locale,
    boxWidth,
    writable,
    relationsEditable,
    scroller,
    attachScroller,
    focus,
    arrowEdit,
    dragged,
    milestones = true,
    cardHref,
    ontoggle,
    onChangeDate,
  }: Props = $props();
</script>

<div
  data-testid="gantt-scroller"
  tabindex="-1"
  class="min-h-0 flex-1 scroll-pt-12 overflow-auto overscroll-contain outline-none"
  {@attach attachScroller}
>
  <div
    class="relative flex min-h-full w-[calc(var(--gantt-title)+var(--gantt-width))] min-w-full flex-col"
  >
    <AxisHeader {axis} scale={chart.scale} {todayX} {today} {locale} />
    <div class="relative flex-1 pb-[calc(var(--fab-room,0px)+var(--safe-bottom))]">
      <!-- Under the rows: a line at each week or month, and the line of today. -->
      <div
        aria-hidden="true"
        class="pointer-events-none absolute inset-y-0 left-(--gantt-title) w-(--gantt-width)"
      >
        {#each chart.scale.lines as x (x)}
          <div class="absolute inset-y-0 w-px bg-border/60" style:left="{x}rem"></div>
        {/each}
        <div
          data-testid="gantt-today-line"
          data-day={today}
          class="absolute inset-y-0 w-0.5 -translate-x-1/2 bg-primary"
          style:left="{todayX}rem"
        ></div>
      </div>
      <Arrows
        arrows={chart.arrows}
        width={axis.width}
        rows={chart.rows.length}
        activeKey={arrowEdit.activeKey}
      />
      <div aria-hidden="true" class="pointer-events-none absolute inset-0">
        <div class="sticky left-0 h-full w-(--gantt-title) border-r bg-background"></div>
      </div>
      <ul role="list" aria-label={m.gantt_rows()} class="relative">
        {#each chart.blocks as block, at (at)}
          <div
            role="presentation"
            class="[contain-intrinsic-block-size:calc(var(--gantt-row)*var(--rows))] [content-visibility:auto]"
            style:--rows={block.length}
          >
            {#each block as line (`${line.kind}:${line.id}`)}
              {#if line.kind === 'group'}
                <GroupRow {line} />
              {:else}
                <BarRow
                  {line}
                  axisWidth={axis.width}
                  {milestones}
                  current={line.id === focus.stop}
                  href={cardHref(line.id)}
                  viaTitle={line.id === focus.viaTitle}
                  pointed={line.id === focus.pointed}
                  onopen={focus.openCard}
                  onopentitle={focus.openFromTitle}
                  onkeys={focus.barKeys}
                  onfocused={focus.barFocused}
                  {ontoggle}
                  draggable={writable}
                  menu={board.canEdit ? rowMenu : undefined}
                  dragged={dragged?.id === line.id ? dragged : undefined}
                />
              {/if}
            {/each}
          </div>
        {:else}
          <li
            data-testid="gantt-empty"
            class="sticky left-0 px-3 py-6 text-center text-muted-foreground"
            style:width="{boxWidth}px"
          >
            {m.gantt_empty()}
          </li>
        {/each}
      </ul>
      <ArrowControls
        arrows={chart.arrows}
        width={axis.width}
        rows={chart.rows.length}
        editable={relationsEditable}
        {scroller}
        selectedKey={arrowEdit.open ? arrowEdit.editing?.key : undefined}
        hoveredKey={arrowEdit.hovered}
        focusedKey={arrowEdit.focused}
        onhover={arrowEdit.setHovered}
        onfocuskey={arrowEdit.setFocused}
        onselect={arrowEdit.select}
        onfocused={arrowEdit.focusedButton}
      />
    </div>
  </div>
</div>

{#snippet rowMenu(cardId: string)}
  {@const card = chart.placed.card(cardId)}
  {#if card}
    <CardMenu
      {board}
      {card}
      title={chart.placed.title(card)}
      dated
      quiet
      onChangeDate={writable ? (id: string) => void onChangeDate(id) : undefined}
    />
  {/if}
{/snippet}
