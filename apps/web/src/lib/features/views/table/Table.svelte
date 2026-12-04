<!--
  A view of a board as a table: a row a card, a column a property.

  The heading row stays at the top, the summary row at the bottom and the
  title column at the left edge while the rest scrolls under them, at every
  width: on a phone it is still a table.
  All of that is CSS. Nothing here asks how wide the page is, so a window
  that changes size does not swap a part of the table for another, and what
  the reader was doing in it (the focus, a text being typed, the place it is
  scrolled to) stays.

  The parts: HeaderCell (the menu and the width of a column), Row (a card),
  GroupHeader, CalculationCell. What they need of the table is in the
  controller, table-controller.svelte.ts; this file lays them out and reads the keys.

  A long table draws a window of its rows (table-window.ts): those near what
  is in sight, the focus, the editor, a drag and the card opened last, and in
  each group a blank for every run of the others. It then tells a screen
  reader how many rows there are and where each drawn one stands.
-->
<script lang="ts">
  import { tick, untrack } from 'svelte';

  import { isComposing, isLetterKey, primaryModifier } from '$lib/keys.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { CalculationOption } from '$lib/logic/properties.ts';
  import { TITLE_COLUMN_ID } from '$lib/logic/wire.ts';
  import { Button } from '$lib/ui/button/index.js';

  import BulkBar from '../BulkBar.svelte';
  import { BULK_ROOM, cardAfter } from '../bulk-bar.ts';
  import type { ViewProps } from '../props.ts';

  import CalculationCell from './CalculationCell.svelte';
  import { calculationOf, calculationOptions, calculationResult } from './calculation-names.ts';
  import { gridTemplate, sortDirection } from './columns.ts';
  import { isMoveKey, movesAcross, rowTo, type MoveKey } from './grid-focus.ts';
  import GroupHeader from './GroupHeader.svelte';
  import HeaderCell from './HeaderCell.svelte';
  import { CELL_FOCUS, DROP_LINE_ROW, ROW, ROW_HEIGHT } from './host.ts';
  import Row from './Row.svelte';
  import { TableController, type RowList } from './table-controller.svelte.ts';
  import { TableWindow } from './table-window.svelte.ts';

  let { board, view, cards, cardHref, onOpenCard }: ViewProps = $props();

  const uid = $props.id();
  const table = new TableController({
    board: () => board,
    view: () => view,
    cards: () => cards,
    cardHref: (cardId) => cardHref(cardId),
    openCard: (cardId) => {
      onOpenCard(cardId);
    },
  });
  const { editing, grid, keeper, rows, columnSort, host, selection } = table;
  const selecting = $derived(selection.ids.length > 0 || selection.selecting);
  const win = new TableWindow({
    lists: () => table.shownLists,
    canAddTo: (list) => table.canAddTo(list),
    looseAdd: () => table.canAddLoose,
    opened: () => board.openCard?.cardId,
    pins: () => [editing.current?.rowId, table.rowMarker?.before],
    dragged: () => table.rows.active?.itemIds ?? [],
  });
  const windowed = $derived(win.windowed);
  $effect(() => {
    win.keepOpened(board.openCard?.cardId);
  });

  const rowDrag = $derived(rows.active);
  // Every row drawn asks whether a pointer carries it: a Set, built once for the carried rows.
  const carriedIds = $derived(rowDrag?.mode === 'pointer' ? rowDrag.itemIds : undefined);
  const rowsCarried = $derived(carriedIds && new Set(carriedIds));
  const columnDrag = $derived(columnSort.active);
  const notice = $derived(rows.notice || columnSort.notice);
  const draggedCard = $derived(rowDrag ? board.card(rowDrag.itemId) : undefined);
  const draggedColumn = $derived(
    columnDrag ? table.columns.find((column) => column.id === columnDrag.itemId) : undefined,
  );
  const titleName = $derived(m['TableComponent.name']());

  /** While the keyboard carries a column, the headings alone stand in the order it would give. */
  const headerTemplate = $derived(
    table.headerColumns === table.columns
      ? undefined
      : gridTemplate(table.headerColumns.map((column) => column.width)),
  );

  // Another view starts at its top left corner, with nothing being edited or selected.
  $effect(() => {
    // Read the identifier: that is what makes this run again for another view.
    const shown = view.id;
    untrack(() => {
      if (shown === '') return;
      keeper.reset();
      win.reset();
      editing.stop();
      table.resetCollapsed();
      selection.clear();
    });
  });
  // After the rows or the columns were drawn anew, one cell is still the Tab stop.
  $effect(() => {
    grid.ensure(table.shownLists, table.headerColumns);
  });
  $effect(() => editing.watch());

  /**
   * The bar of the selection went: the focus goes to the first cell of a row
   * it names, through the grid. Where its Delete left no row, to the cell that
   * adds one, else to the headings.
   */
  function backToGrid(cardIds: readonly string[], deleted: boolean): void {
    const scroller = table.scroller;
    if (!scroller) return;
    const rows = [...scroller.querySelectorAll<HTMLElement>('[data-card]')];
    const cell =
      cardAfter(rows, cardIds, deleted)?.querySelector<HTMLElement>('[data-cell]') ??
      scroller.querySelector<HTMLElement>('[data-cell][data-kind="add"]') ??
      scroller.querySelector<HTMLElement>('[data-cell][data-kind="header"]');
    if (cell) grid.focus(cell);
  }

  /**
   * Moves the focus from `cell` as `key` says. Up and down a table drawn in
   * part, by every row it has: a row not drawn is drawn first where it is,
   * and focused once it is.
   */
  async function move(cell: HTMLElement, key: MoveKey, whole: boolean): Promise<void> {
    const from = grid.rowOf(cell);
    if (!windowed || !movesAcross(key, whole) || from === undefined) {
      const next = grid.next(cell, key, whole);
      if (next && next !== cell) grid.focus(next);
      return;
    }
    const to = rowTo(win.rowIds, from, key);
    if (to === undefined || to === from) return;
    if (!grid.row(to)) {
      win.reach(to);
      await tick();
    }
    const row = grid.row(to);
    const next = row && grid.cellIn(row, cell, key);
    if (next) grid.focus(next);
  }

  /** Enter on a cell does what a press on it does. */
  function activate(cell: HTMLElement): void {
    (cell.querySelector<HTMLElement>('[data-activate]') ?? cell).click();
  }

  function onKeyDown(event: KeyboardEvent): void {
    if (event.defaultPrevented || isComposing(event)) return;
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;
    if (editing.current) {
      // The keys are the editor's. Escape that it left alone ends the editing.
      if (event.key === 'Escape') {
        event.preventDefault();
        editing.stop(true);
      }
      return;
    }
    const cell = grid.cellOf(target);
    if (!cell) return;
    if (target !== cell) {
      // A control inside the cell has the focus: Escape goes back to the cell.
      if (event.key === 'Escape') {
        event.preventDefault();
        grid.focus(cell);
      }
      return;
    }
    if (event.altKey || event.shiftKey) return;
    const primary = primaryModifier(event);
    if ((event.ctrlKey || event.metaKey) && !primary) return;
    if (isMoveKey(event.key)) {
      event.preventDefault();
      // A row gone before it was drawn leaves the focus where it is.
      void move(cell, event.key, primary).catch(() => undefined);
    } else if (primary) {
      return;
    } else if (isLetterKey(event, 'x') && table.canEdit) {
      // X takes the row of the cell into the selection, or out of it, on any layout.
      const cardId = cell.closest<HTMLElement>('[data-card]')?.dataset.card;
      if (cardId === undefined) return;
      event.preventDefault();
      selection.toggle(cardId);
    } else if (event.key === 'Enter' || event.key === 'F2') {
      event.preventDefault();
      activate(cell);
    } else if (event.key === ' ' && cell.dataset.kind === 'checkbox') {
      event.preventDefault();
      activate(cell);
    }
  }

  /** The row dragged by a pointer is drawn at the pointer, but never left of the table. */
  function overlayX(x: number): number {
    return Math.max(x, table.scroller?.getBoundingClientRect().left ?? x);
  }
</script>

{#snippet addRow(list: RowList | undefined, rowIndex: number)}
  {@const dropHere = list !== undefined && table.rowMarker?.endOf === list.id}
  <div
    role="row"
    aria-rowindex={windowed ? rowIndex : undefined}
    {@attach win.measure(`add:${list?.id ?? ''}`)}
    data-nav-row
    data-row="add:{list?.id ?? ''}"
    data-drop-before={dropHere ? '' : undefined}
    class={['relative flex border-t', dropHere && DROP_LINE_ROW]}
  >
    <div
      role="gridcell"
      tabindex="-1"
      data-cell
      data-kind="add"
      data-col="*"
      class={['sticky start-0 flex items-center px-1', ROW_HEIGHT, CELL_FOCUS]}
    >
      <Button
        variant="ghost"
        size="sm"
        class="text-muted-foreground roomy:min-h-touch"
        data-activate
        data-inner
        tabindex={-1}
        onclick={() => void table.addCard(list)}
      >
        {m['TableComponent.plus-new']()}
      </Button>
    </div>
  </div>
{/snippet}

<div
  class="relative h-full"
  data-testid="table-view"
  style:--bulk-room={selection.ids.length > 0 ? BULK_ROOM : undefined}
  {@attach selection.attach}
>
  <p id="{uid}-help" class="sr-only">
    {m.table_keys_help()}
    {#if table.canEdit}{m.table_keys_select_help()}{/if}
  </p>
  <!-- svelte-ignore a11y_interactive_supports_focus (the cells of a grid take the focus, not the grid) -->
  <div
    bind:this={table.scroller}
    role="grid"
    aria-label={view.title || m['Sidebar.untitled-view']()}
    aria-describedby="{uid}-help"
    aria-readonly={table.canEdit ? undefined : 'true'}
    aria-multiselectable={table.canEdit ? 'true' : undefined}
    aria-rowcount={windowed ? win.layout.rowCount : undefined}
    data-testid="table"
    data-scrolled={table.sideways ? '' : undefined}
    data-drag-scroll={columnDrag ? 'x' : 'y'}
    data-dragging={(rowDrag ?? columnDrag)?.mode}
    class={[
      'group/table h-full scroll-py-9 overflow-auto overscroll-contain [--table-title:10rem] @columns/pane:[--table-title:14rem] @header/pane:[--table-title:22rem] webkit:[overflow-anchor:none] roomy:scroll-py-11',
      (rowDrag ?? columnDrag)?.mode === 'pointer' && 'cursor-grabbing',
      // Rows measured above what is in sight scroll the table themselves (table-window.svelte.ts).
      windowed && 'relative [overflow-anchor:none]',
    ]}
    style:--table-columns={table.template}
    style:--table-title={table.liveTitleWidth === undefined
      ? undefined
      : `${table.liveTitleWidth}px`}
    onkeydown={onKeyDown}
    {@attach keeper.attach}
    {@attach grid.attach}
    {@attach rows.attach}
    {@attach columnSort.attach}
    {@attach win.attach}
  >
    <div class="w-max min-w-full">
      <!-- The rows draw the line above them; the first one's lies under the line of the headings. -->
      <div role="rowgroup" data-sticky="top" class="sticky top-0 z-20 -mb-px">
        <div
          role="row"
          aria-rowindex={windowed ? 1 : undefined}
          data-nav-row
          data-row="header"
          data-drag-list="columns"
          data-drag-scope="column"
          class={ROW}
          style:grid-template-columns={headerTemplate}
        >
          <HeaderCell
            id={TITLE_COLUMN_ID}
            name={titleName}
            pinned
            sorted={sortDirection(view.fields.sort, TITLE_COLUMN_ID)}
            canEdit={table.canEdit}
            actions={table.headerActions(TITLE_COLUMN_ID)}
            width={table.liveTitleWidth}
            {...table.resize.handlers(TITLE_COLUMN_ID)}
          />
          {#each table.headerColumns as column (column.id)}
            <HeaderCell
              id={column.id}
              name={column.template.name}
              sorted={sortDirection(view.fields.sort, column.id)}
              canEdit={table.canEdit}
              actions={table.headerActions(column.id)}
              dragging={columnDrag?.mode === 'pointer' && columnDrag.itemId === column.id}
              carried={columnDrag?.mode === 'keyboard' && columnDrag.itemId === column.id}
              drop={table.columnMarker?.id === column.id ? table.columnMarker.side : undefined}
              width={table.resize.live?.id === column.id ? table.resize.live.width : column.width}
              {...table.resize.handlers(column.id)}
            />
          {/each}
          <div role="presentation" class="border-b bg-background"></div>
        </div>
      </div>

      {#each table.shownLists as list, listAt (list.id)}
        {@const shape = win.layout.lists[listAt]}
        <div role="rowgroup" data-drag-list={list.id} data-list={list.id}>
          {#if list.group}
            <GroupHeader
              rowId="group:{list.group.option.id}"
              name={table.groupName(list.group)}
              color={table.groupColor(list.group)}
              count={list.group.cards.length}
              collapsed={list.collapsed}
              canAdd={table.canAddTo(list)}
              dropInto={list.collapsed && table.rowMarker?.endOf === list.id}
              onToggle={() => {
                table.toggleGroup(list);
              }}
              onAdd={() => void table.addCard(list)}
              rowIndex={windowed ? shape?.headerIndex : undefined}
              measure={win.measure(`group:${list.id}`)}
            />
          {/if}
          {#each shape?.pieces ?? [] as piece (piece.kind === 'row' ? list.rows[piece.index]?.card.id : ` ${piece.key}`)}
            {@const entry = piece.kind === 'row' ? list.rows[piece.index] : undefined}
            {#if piece.kind === 'blank'}
              <div role="presentation" style:height="{piece.height}px"></div>
            {:else if entry}
              {@const card = entry.card}
              {@const editingColumn =
                editing.current?.rowId === card.id ? editing.current.columnId : undefined}
              {@const dragging = rowsCarried?.has(card.id) ?? false}
              {@const carried = rowDrag?.mode === 'keyboard' && rowDrag.itemId === card.id}
              {@const dropBefore = table.rowMarker?.before === card.id}
              <Row
                {board}
                {card}
                columns={table.columns}
                {host}
                {editingColumn}
                draggable={table.canDragRows}
                {dragging}
                {carried}
                {dropBefore}
                level={entry.level}
                hasChildren={entry.hasChildren}
                collapsed={entry.collapsed}
                showIndent={table.hasHierarchy}
                selected={selection.has(card.id)}
                {selecting}
                dragAt={windowed ? piece.at : undefined}
                rowIndex={windowed ? piece.rowIndex : undefined}
                measure={win.measure(card.id)}
              />
            {/if}
          {/each}
          {#if !list.collapsed && table.canAddTo(list)}
            {@render addRow(list, shape?.addIndex ?? 0)}
          {/if}
        </div>
      {/each}
      {#if table.canAddLoose}
        <div role="rowgroup">{@render addRow(undefined, win.layout.looseAddIndex)}</div>
      {/if}

      <div role="rowgroup" data-sticky="bottom" class="sticky bottom-0 z-20">
        <div
          role="row"
          aria-rowindex={windowed ? win.layout.totalsIndex : undefined}
          data-nav-row
          data-row="calculations"
          class={['group/calculations', ROW]}
        >
          {#each [table.titleColumn, ...table.columns] as column (column.id)}
            {@const option = calculationOf(view.fields.columnCalculations, column.template)}
            <CalculationCell
              id={column.id}
              name={column.template.name}
              pinned={column.id === TITLE_COLUMN_ID}
              {option}
              result={calculationResult(option, cards, column.template, table.context)}
              options={calculationOptions(column.template)}
              canEdit={table.canEdit}
              onChoose={(chosen: CalculationOption) => {
                table.chooseCalculation(column.id, chosen);
              }}
            />
          {/each}
          <div role="presentation" class="border-t bg-background"></div>
        </div>
      </div>
      {#if selection.ids.length > 0}
        <!-- Room to scroll the last rows out from under the bar of the selection. -->
        <div role="presentation" class="h-[calc(var(--fab-room,0px)+var(--bulk-room,0px))]"></div>
      {/if}
    </div>
  </div>

  <div class="sr-only" aria-live="assertive" aria-atomic="true" data-testid="table-row-announcer">
    {rows.announcement}
  </div>
  <div
    class="sr-only"
    aria-live="assertive"
    aria-atomic="true"
    data-testid="table-column-announcer"
  >
    {columnSort.announcement}
  </div>
  <div class="sr-only" role="status" data-testid="table-status">{table.said}</div>
  <p data-testid="selection-status" class="sr-only" role="status">
    {selection.ids.length > 0 && table.canEdit
      ? m.bulk_selected_count({ count: selection.ids.length })
      : ''}
  </p>
  {#if selection.ids.length > 0 && table.canEdit}
    <BulkBar {board} {view} {selection} liveCount={false} onLeave={backToGrid} />
  {/if}
</div>

{#if notice}
  <!-- What letting go would do when that is not plain to see. -->
  <div
    data-testid="table-notice"
    class="pointer-events-none fixed inset-x-0 top-[calc(var(--safe-top)+0.5rem)] z-60 flex justify-center px-3"
  >
    <span
      class="rounded-full bg-foreground px-3 py-1 text-center text-sm font-medium text-background shadow-lg"
    >
      {notice}
    </span>
  </div>
{/if}

{#if rowDrag?.mode === 'pointer' && rows.overlay}
  <!-- Under the pointer, above everything, and never in the way of what is beneath. -->
  <div
    data-drag-overlay={rowDrag.itemId}
    aria-hidden="true"
    class={[
      'pointer-events-none fixed top-0 left-0 z-50 flex max-w-64 items-center gap-1 rounded-md border bg-background px-3 shadow-lg ring-2 ring-ring will-change-transform',
      ROW_HEIGHT,
      rowDrag.outside && 'opacity-50',
    ]}
    style:translate="{overlayX(rows.overlay.x)}px {rows.overlay.y}px"
  >
    {#if draggedCard?.fields.icon}<span class="shrink-0">{draggedCard.fields.icon}</span>{/if}
    <span class="truncate">{draggedCard?.title || m['KanbanCard.untitled']()}</span>
  </div>
{/if}

{#if columnDrag?.mode === 'pointer' && columnSort.overlay && draggedColumn}
  <div
    data-drag-overlay={columnDrag.itemId}
    aria-hidden="true"
    class={[
      'pointer-events-none fixed top-0 left-0 z-50 flex items-center rounded-md border bg-background px-3 font-medium text-muted-foreground shadow-lg ring-2 ring-ring will-change-transform',
      ROW_HEIGHT,
      columnDrag.outside && 'opacity-50',
    ]}
    style:width="{columnDrag.width}px"
    style:translate="{columnSort.overlay.x}px {columnSort.overlay.y}px"
  >
    <span class="truncate">{draggedColumn.template.name}</span>
  </div>
{/if}
