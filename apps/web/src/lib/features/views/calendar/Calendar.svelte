<!--
  Calendar view: places cards by one date property across Month, Week (bars /
  agenda), Week Time-Grid (7-day wide / 3-day narrow), and Day Time-Grid
  (1-day) modes. Period and selected day live above the rendered layout so
  viewport resizes preserve state; scale is persisted per view on this device.
-->
<script lang="ts">
  import { tick, untrack } from 'svelte';

  import { faceProperties } from '$lib/components/card-face/face.ts';
  import BottomSheet from '$lib/components/sheet/BottomSheet.svelte';
  import { focusAdrift } from '$lib/focus.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { overlayPresentation } from '$lib/layout/presentation.ts';
  import { fingerPointer, page, PaneRoom } from '$lib/layout/room.svelte.ts';
  import {
    datesWritable,
    displayProperty,
    weekOf,
    weeksOfMonth,
    type BarGrip,
  } from '$lib/logic/calendar.ts';
  import { addDays, dateOfInstant, type CalendarDate, type DateValue } from '$lib/logic/dates.ts';
  import type { Days } from '$lib/logic/dependencies.ts';
  import type { Card } from '$lib/logic/wire.ts';
  import { registerNewCard } from '$lib/state/new-card.ts';

  import type { ViewProps } from '../props.ts';

  import DayList from './DayList.svelte';
  import DayOverlay from './DayOverlay.svelte';
  import DayPicker from './DayPicker.svelte';
  import DragChip from './DragChip.svelte';
  import MiniMonth from './MiniMonth.svelte';
  import MonthGrid from './MonthGrid.svelte';
  import TimeGrid from './TimeGrid.svelte';
  import Toolbar from './Toolbar.svelte';
  import Undated from './Undated.svelte';
  import WeekAgenda from './WeekAgenda.svelte';
  import { CardDrag } from './card-drag.svelte.ts';
  import { MinuteClock } from './clock.svelte.ts';
  import { CardMaker } from './making.svelte.ts';
  import { periodTitle } from './period-title.ts';
  import { isTimeGrid, Period, type Scale } from './period.svelte.ts';
  import { Placed } from './placed.ts';
  import { TimeGridDrag } from './time-grid-drag.svelte.ts';
  import { buildTimeGridLayout } from './time-grid-layout.ts';
  import { UndatedColumn } from './undated-column.svelte.ts';
  import { moveCardTime, moveCardToAllDay, resizeCardTime, writeDays } from './write.ts';

  let { board, view, cards, cardHref, onOpenCard }: ViewProps = $props();

  const locale = $derived(board.workspace.locale);
  const regional = $derived(board.workspace.regional);
  const templates = $derived(board.board?.cardProperties ?? []);
  const template = $derived(displayProperty(view.fields.dateProperty, templates));
  const clock = new MinuteClock();
  const nowMs = $derived(clock.now);
  const today = $derived(dateOfInstant(nowMs, regional.timeZone));

  const period = new Period(
    untrack(() => view.id),
    untrack(() => today),
  );
  const month = $derived(period.month);
  const selected = $derived(period.selected);
  const scale = $derived(period.scale);
  const timeGrid = $derived(isTimeGrid(scale));

  const box = new PaneRoom();
  const bars = $derived(box.columns);
  const narrow = $derived(!bars);
  const sheet = $derived(overlayPresentation(page.stage) === 'sheet');
  let dayOpen = $derived<boolean>(bars && false);

  const undated = new UndatedColumn({
    sheet: () => sheet,
    onOpenCard: (cardId: string) => {
      onOpenCard(cardId);
    },
    onopen: () => {
      dayOpen = false;
    },
  });

  const weekFirst = $derived(
    scale === 'week' || (scale === 'week-time' && !narrow)
      ? weekOf(selected, regional.weekStart)[0]
      : undefined,
  );
  const weeks = $derived.by(() => {
    if (scale === 'day-time') return [[selected]];
    if (scale === 'week-time' && narrow) return period.weeks(regional.weekStart, true);
    if (weekFirst) return [weekOf(weekFirst, regional.weekStart)];
    return weeksOfMonth(month, regional.weekStart);
  });
  const visibleDays = $derived(weeks[0] ?? [selected]);
  const placed = $derived(new Placed(cards, template, regional, locale, weeks.flat()));
  const timeLayout = $derived(
    timeGrid
      ? buildTimeGridLayout(cards, placed.spans, template, visibleDays, regional.timeZone)
      : undefined,
  );

  const finger = $derived(fingerPointer.current);
  let body: HTMLElement | undefined;

  function attachBody(element: HTMLElement): () => void {
    body = element;
    const left = (): void => {
      undated.left();
    };
    element.addEventListener('focusin', left);
    return () => {
      element.removeEventListener('focusin', left);
    };
  }

  function focusDay(): void {
    body
      ?.querySelector<HTMLElement>(
        `[data-day="${selected}"][data-day-button], [data-day="${selected}"] [data-day-button]`,
      )
      ?.focus();
  }

  function select(date: CalendarDate): void {
    period.select(date);
  }

  function setScale(next: Scale): void {
    dayOpen = false;
    period.scale = next;
  }

  function step(by: number): void {
    dayOpen = false;
    period.step(by, today, narrow);
  }

  function goToday(): void {
    dayOpen = false;
    period.goTo(today);
  }

  function pick(date: CalendarDate): void {
    undated.open = false;
    select(date);
    if (bars && !timeGrid) dayOpen = true;
  }

  function selectOnly(date: CalendarDate): void {
    undated.open = false;
    select(date);
  }

  async function move(by: number): Promise<void> {
    select(addDays(selected, by));
    await tick();
    focusDay();
  }

  const writable = $derived(datesWritable(template));
  const creatable = $derived(writable && board.canEdit);
  const rows = $derived({
    placed,
    templates,
    shownProperties: view.fields.shownProperties,
    users: board.workspace.users,
    cardHref,
    board,
    onChangeDate: writable
      ? (cardId: string, line: HTMLElement | undefined) => void changeDate(cardId, line)
      : undefined,
  });
  const fixed = $derived(
    writable
      ? undefined
      : m.calendar_dates_fixed({
          property: template?.name ?? m['PropertyType.CreatedTime'](),
        }),
  );
  const lists = $derived({ ...rows, today, fixed });

  let writing = $state(0);

  async function applyCardWrite(
    cardId: string,
    run: (card: Card, property: NonNullable<typeof template>) => Promise<boolean>,
    settleFocus = false,
    expectedTemplateId?: string,
  ): Promise<void> {
    const card = placed.card(cardId);
    if (!board.canEdit || !card || !template || !datesWritable(template)) return;
    if (expectedTemplateId !== undefined && template.id !== expectedTemplateId) return;
    writing += 1;
    void run(card, template).finally(() => {
      writing -= 1;
    });
    if (!settleFocus) return;
    await tick();
    if (focusAdrift(undated.button)) undated.button?.focus();
  }

  const dropCard = (cardId: string, grip: BarGrip, days: Days, templateId?: string): void => {
    void applyCardWrite(
      cardId,
      (card, prop) => writeDays(board, card, prop, grip, days, regional.timeZone),
      true,
      templateId,
    );
  };

  const drag = new CardDrag({
    days: (cardId: string) => placed.span(cardId),
    enabled: () => creatable && !timeGrid,
    ondrop: dropCard,
  });

  const timeDrag = new TimeGridDrag({
    enabled: () => creatable && timeGrid,
    templateId: () => (template && datesWritable(template) ? template.id : undefined),
    timeZone: () => regional.timeZone,
    block: (id, date) => timeLayout?.byDay.get(date)?.find((item) => item.id === id),
    days: (id) => placed.span(id),
    onMoveTime: (id, date, min, tid) => {
      void applyCardWrite(
        id,
        (card, prop) => moveCardTime(board, card, prop, date, min, regional.timeZone),
        true,
        tid,
      );
    },
    onResizeTime: (id, date, min, tid) => {
      void applyCardWrite(
        id,
        (card, prop) => resizeCardTime(board, card, prop, date, min, regional.timeZone),
        false,
        tid,
      );
    },
    onConvertToAllDay: (id, day, tid) => {
      void applyCardWrite(
        id,
        (card, prop) => moveCardToAllDay(board, card, prop, day, regional.timeZone),
        true,
        tid,
      );
    },
    onCreateRange: (date, value, tid) => {
      void maker.on(date, value, tid);
    },
    onDropAllDay: dropCard,
  });

  let activeTemplateId: string | undefined;
  $effect(() => {
    const id = template?.id;
    if (activeTemplateId !== undefined && id !== activeTemplateId) timeDrag.cancel();
    activeTemplateId = id;
  });

  const maker = new CardMaker(() => ({ board, view, templates, template }), {
    select,
    focusDay,
    onOpenCard: (cardId: string) => {
      onOpenCard(cardId);
    },
  });
  const createOn = (date: CalendarDate): void => {
    void maker.on(date);
  };
  const createOnTime = (date: CalendarDate, value: DateValue): void => {
    void maker.on(date, value);
  };
  const openDatePicker = (cardId: string, line: HTMLElement | undefined): void => {
    void changeDate(cardId, line);
  };
  const moveDays = (by: number): void => {
    void move(by);
  };

  $effect(() => {
    if (!creatable) return;
    return registerNewCard(view.id, () => maker.on(period.selected));
  });

  // ------------------------------------------------------ changing a date

  let changing = $state<string | undefined>(undefined);
  let pickerOpen = $state(false);
  let changingLine = $state<HTMLElement | null>(null);

  async function changeDate(cardId: string, line?: HTMLElement): Promise<void> {
    changingLine = line && body?.contains(line) ? line : null;
    dayOpen = false;
    undated.open = false;
    changing = cardId;
    await tick();
    pickerOpen = true;
  }

  async function moved(date: CalendarDate): Promise<void> {
    const onDay = body?.contains(document.activeElement) ?? false;
    select(date);
    await tick();
    if (onDay) focusDay();
  }

  async function pickerClosed(dated: boolean): Promise<void> {
    await tick();
    const back = changingLine?.isConnected
      ? changingLine.querySelector<HTMLElement>('[data-card-menu]')
      : null;
    changingLine = null;
    if (back) back.focus();
    else if (dated) focusDay();
    else undated.button?.focus();
  }
</script>

<div
  data-testid="calendar"
  data-settling={writing > 0 ? '' : undefined}
  data-month="{month.year}-{String(month.month).padStart(2, '0')}"
  data-selected={selected}
  data-scale={scale}
  data-layout={box.measured ? (bars ? 'bars' : 'mini') : undefined}
  class="flex h-full min-h-0 flex-col"
>
  <Toolbar
    title={periodTitle(scale, weeks, month, locale, today)}
    {scale}
    {narrow}
    onscale={setScale}
    onstep={step}
    ontoday={goToday}
    undated={placed.undated.length}
    undatedOpen={undated.open}
    bind:undatedButton={undated.button}
    onundated={() => void undated.toggle()}
  />

  <div
    class="relative flex min-h-0 flex-1 flex-col"
    {@attach box.attach}
    {@attach drag.attach}
    {@attach timeDrag.attach}
  >
    <div
      class={['relative flex min-h-0 flex-1 flex-col', !bars && !timeGrid && 'overflow-y-auto']}
      {@attach attachBody}
    >
      {#if !box.measured}
        <!-- Measured first: what is drawn depends on the width. -->
      {:else if timeGrid && timeLayout}
        <TimeGrid
          days={visibleDays}
          {scale}
          {narrow}
          {placed}
          layout={timeLayout}
          {today}
          {selected}
          {nowMs}
          {finger}
          editable={creatable}
          {board}
          {fixed}
          {cardHref}
          {onOpenCard}
          onselect={selectOnly}
          onmoveDay={moveDays}
          onscale={setScale}
          onCreateAllDay={creatable ? createOn : undefined}
          onCreateTime={creatable ? createOnTime : undefined}
          onChangeDate={creatable ? openDatePicker : undefined}
          preview={timeDrag.preview}
          allDayPreview={timeDrag.allDayPreview}
        />
      {:else if bars}
        <MonthGrid
          {weeks}
          week={scale === 'week'}
          shownOf={(card: Card) => faceProperties(card, templates, view.fields.shownProperties)}
          {placed}
          {month}
          {today}
          {selected}
          {finger}
          {cardHref}
          {onOpenCard}
          onpick={pick}
          onmove={moveDays}
          oncreate={creatable ? createOn : undefined}
          draggable={creatable}
          dragging={drag.preview}
        />
      {:else if scale === 'week'}
        <div
          class={[
            'flex min-h-0 flex-1 flex-col',
            board.canEdit && 'pb-[calc(var(--safe-bottom)+5rem)]',
          ]}
        >
          <WeekAgenda
            week={weeks[0] ?? []}
            {placed}
            {today}
            {selected}
            rows={{ ...rows, onOpenCard }}
            {fixed}
            onpick={pick}
            onmove={moveDays}
            oncreate={creatable ? createOn : undefined}
          />
        </div>
      {:else}
        <MiniMonth {weeks} {placed} {month} {today} {selected} onpick={pick} onmove={moveDays} />
        <div
          class={[
            'box-content flex min-h-36 flex-1 flex-col border-t',
            board.canEdit ? 'pb-[calc(var(--safe-bottom)+5rem)]' : 'pb-(--safe-bottom)',
          ]}
        >
          <DayList
            date={selected}
            {...lists}
            {onOpenCard}
            oncreate={creatable ? createOn : undefined}
          />
        </div>
      {/if}
    </div>

    {#if undated.open && !sheet}
      <div
        data-testid="undated-panel"
        class={[
          'absolute inset-y-0 right-0 z-30 flex w-80 max-w-full flex-col border-l bg-background pb-(--safe-bottom) shadow-lg',
          (drag.preview ?? timeDrag.preview ?? timeDrag.allDayPreview ?? timeDrag.active) &&
            'pointer-events-none opacity-30',
        ]}
        {@attach undated.attach}
      >
        <Undated
          {...rows}
          onOpenCard={(cardId: string) => void undated.openCard(cardId)}
          onclose={undated.close}
        />
      </div>
    {/if}
  </div>
</div>

<DayPicker
  bind:cardId={changing}
  bind:open={pickerOpen}
  line={changingLine}
  {board}
  {placed}
  {template}
  {selected}
  {today}
  {sheet}
  onmoved={(date: CalendarDate) => void moved(date)}
  onclosed={(dated: boolean) => void pickerClosed(dated)}
/>

{#if sheet}
  <BottomSheet
    bind:open={undated.open}
    returnFocus={() => undated.button}
    title={m.calendar_undated_count({ count: placed.undated.length })}
  >
    <Undated {...rows} onOpenCard={(cardId: string) => void undated.openCard(cardId)} />
  </BottomSheet>
{/if}

<DragChip preview={drag.preview} at={drag.at} {placed} />

{#if bars && !timeGrid}
  <DayOverlay
    bind:open={dayOpen}
    {sheet}
    {finger}
    {selected}
    {locale}
    {lists}
    mayFocusDay={() => !undated.open}
    {focusDay}
    {onOpenCard}
    oncreate={creatable ? createOn : undefined}
  />
{/if}
